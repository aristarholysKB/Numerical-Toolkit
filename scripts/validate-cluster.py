"""Exercise multi-process scheduling, artifact integrity, retries and optional paired timings."""
import argparse
import copy
import json
import math
import os
from pathlib import Path
import random
import signal
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]


def provider(root):
    x = json.loads(Path("request.json").read_text())["parameters"]["x"]["value"]
    begin = time.monotonic()
    if (root/"reject").exists():
        (root/"reject").unlink()
        sys.exit(7)
    time.sleep(.20)
    end = time.monotonic()
    (root/f"{int(x)}.times").write_text(json.dumps([begin, end]))
    data = {"outputs":{"y":{"value":2*x+3,"unit":"K"}},
            "status":"succeeded","convergence":{"converged":True}}
    Path("result.json").write_text(json.dumps(data))


def validate(binary, root, timed):
    env = dict(os.environ, NTK_WORKER_PROFILES=str(root), TMPDIR=str(root))
    path = root/"plan.json"
    plan = json.loads((ROOT/"examples/cluster.json").read_text())
    plan["jobs"].append(dict(plan["jobs"][0], id="duplicate"))

    def command(spec, name):
        path.write_text(json.dumps(spec))
        return [binary, "cluster", "run", "--workspace", root/name, "--plan", path]

    def run(spec, name, ok=True):
        proc = subprocess.run(command(spec, name), env=env, capture_output=True, timeout=60)
        assert (proc.returncode==0)==ok,(proc.stderr,proc.stdout)
        return json.loads(proc.stdout) if proc.stdout else None

    def output(report, job, name):
        obj = root/name/"cluster"/report["jobs"][job]["artifact"]
        return json.loads(obj.read_text())["output"]

    report = run(plan, "first")
    assert report["unique_tasks"]==2
    assert report["jobs"]["duplicate"]["key"]==report["jobs"]["integral"]["key"]
    assert math.isclose(output(report, "integral", "first")["report"]["integral"], 8/3)
    assert output(report, "interpolation", "first")["values"]==[2.5]
    assert all(r["status"]=="reused" for r in run(plan,"first")["jobs"].values())
    damaged = root/"first/cluster"/report["jobs"]["integral"]["artifact"]
    record = json.loads(damaged.read_text())
    record["output"]["report"]["integral"] = 100
    damaged.write_text(json.dumps(record))
    run(plan, "first", False)
    bad = copy.deepcopy(plan)
    bad["jobs"][0]["needs"].update(gpus=1, vram_mib=512)
    run(bad, "invalid", False)
    bad["jobs"][0]["task"]["job"] = {"kind":"adapt_line_mesh"}
    bad["jobs"][0]["needs"] = {"cpu":1, "ram_mib":64}
    run(bad, "invalid", False)

    cfg = dict(version=1,driver={"kind":"generic"},model_id="fixture",solver_revision="test",
               executable=sys.executable,model="model.txt",inputs={"x":"W"},outputs={"y":"K"},
               args=[str(Path(__file__).resolve()),"--provider", str(root)],output_file="result.json",
               output_format={"kind":"json"}, timeout_ms=10000,cache=False)
    (root/"model.txt").write_text("y=2x+3")
    profile = root/"linear.json"
    profile.write_text(json.dumps(cfg))
    identity = json.loads(subprocess.check_output([binary,"solver","inspect","--profile",profile,
                                                   "--workspace",root]))["identity"]
    jobs = [dict(id="j"+str(i),priority=5-i,expected_ms=200, needs={"cpu":1,"ram_mib":64},
                 task=dict(kind="solver",profile="linear",identity=identity,parameters={"x":i}))
            for i in range(4)]
    serial = dict(plan,jobs=[dict(j,license="demo") for j in jobs[:2]])
    result = run(serial,"licenses")
    intervals = [json.loads((root/f"{i}.times").read_text()) for i in range(2)]
    assert intervals[0][1] <= intervals[1][0]
    assert all(j["heartbeats"]>=2 for j in result["jobs"].values())
    (root/"reject").touch()
    retry = dict(plan,jobs=jobs[:1])
    attempts = run(retry,"retry")["jobs"]["j0"]["attempts"]
    assert len(attempts)==2 and "error" in attempts[0] and attempts[0]["worker"]!=attempts[1]["worker"]
    assert run(dict(retry,jobs=[dict(jobs[0],task=dict(jobs[0]["task"],identity="sha256:"+"0"*64))]),
               "foreign",False)["jobs"]["j0"]["status"]=="failed"

    # A stop is bound to the displayed controller run. A restart ignores the old token.
    proc = subprocess.Popen(command(retry,"halt"), env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        until=time.monotonic()+15
        registry=root/"halt/cluster/registry.json"
        while time.monotonic()<until:
            if registry.exists():
                active=json.loads(registry.read_text())
                if active["jobs"]["j0"]["pid"]:
                    (registry.parent/"stop").write_text(active["run_id"])
                    break
            time.sleep(.005)
        stdout,stderr=proc.communicate(timeout=30)
        assert proc.returncode!=0 and json.loads(stdout)["jobs"]["j0"]["status"]=="cancelled",stderr
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    assert run(retry,"halt")["complete"]

    disconnected = False
    if os.name=="posix":
        # Interrupt only the first worker of this private fixture before its solver completes.
        proc = subprocess.Popen(command(retry,"lost"), env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            until = time.monotonic()+15
            registry = root/"lost/cluster/registry.json"
            while time.monotonic()<until:
                if registry.exists():
                    current = json.loads(registry.read_text())["jobs"]["j0"]
                    if current["pid"] and not current["attempts"]:
                        os.kill(current["pid"],signal.SIGKILL)
                        disconnected = True
                        break
                time.sleep(.005)
            stdout, stderr = proc.communicate(timeout=30)
            assert disconnected and proc.returncode==0, stderr
            attempts = json.loads(stdout)["jobs"]["j0"]["attempts"]
            assert len(attempts)==2 and "error" in attempts[0]
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
    summary = dict(version=report["version"], test="synthetic 200 ms delay plus y=2x+3",
                   worker_killed=disconnected, reassigned=True, serialized_license=True,
                   tamper_detected=True, duplicate_requests=3, unique_tasks=report["unique_tasks"])
    if timed:
        runs = []
        for seed in [17,91,130,513,610]:
            order = [1,2]
            random.Random(seed).shuffle(order)
            trial = {"seed":seed}
            for count in order:
                label = f"w{count}-{seed}"
                spec = dict(plan,workers=plan["workers"][:count],jobs=jobs)
                start = time.perf_counter()
                result = run(spec,label)
                trial[f"workers_{count}"] = time.perf_counter()-start
                for i in range(4):
                    assert output(result,f"j{i}",label)["outputs"]["y"]["value"]==2*i+3
            trial["speedup"] = trial["workers_1"]/trial["workers_2"]
            runs.append(trial)
        rng = random.Random(261)
        ratio = [r["speedup"] for r in runs]
        medians = sorted(statistics.median(rng.choices(ratio,k=len(runs))) for _ in range(4000))
        summary.update(runs=runs, median_speedup=statistics.median(ratio),
                       parallel_efficiency=statistics.median(ratio)/2, bootstrap_95=[medians[99],medians[3899]],
                       max_abs_error=0, evaluations_per_run=4)
    return summary


if __name__=="__main__":
    if sys.argv[1]=="--provider":
        provider(Path(sys.argv[2]))
    else:
        parser=argparse.ArgumentParser(description=__doc__)
        parser.add_argument("binary", type=Path)
        parser.add_argument("--output", type=Path)
        args=parser.parse_args()
        with tempfile.TemporaryDirectory(prefix="ntk-cluster-") as temp:
            evidence=validate(args.binary.resolve(),Path(temp),args.output is not None)
        print(evidence)
        if args.output:
            args.output.parent.mkdir(exist_ok=True,parents=True)
            args.output.write_text(json.dumps(evidence,indent=2)+"\n")
