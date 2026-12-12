"""Reproduce NTK 1.2 acceptance from archived observations and a separate test solver."""
import argparse
import csv
import json
import math
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
JOBS = ROOT/"examples/studies"


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def write(path, obj):
    path.write_text(json.dumps(obj, indent=2, allow_nan=False)+"\n", encoding="utf-8")


def run(binary, job, work, profile=None, codes=(0,)):
    path = work/"job.json"
    write(path, job)
    args = [binary, "study", "--job", path, "--workspace", work]
    if profile:
        args += ["--profile", profile]
    result = subprocess.run(args, capture_output=True, timeout=90)
    assert result.returncode in codes, result.stderr.decode(errors="replace")
    return json.loads(result.stdout)["report"]


def wait_file(path, proc):
    end = time.monotonic()+15
    while not path.exists():
        assert proc.poll() is None and time.monotonic() < end, f"process stopped before {path}"
        time.sleep(0.01)


def test_solver(control):
    req = read(Path("request.json"))
    x = req["parameters"]["x"]["value"]
    with (control/"calls").open("a") as out:
        print(x, file=out)
    if (control/"hold").exists():
        (control/"started").touch()
        while (control/"hold").exists():
            time.sleep(.02)
    if (control/"fail").exists():
        sys.exit(7)
    t=req["parameters"].get("time",{}).get("value",0)
    outputs={"y":{"value":2*x+3+t,"unit":"degC"}}
    if (control/"pareto").exists():
        outputs["z"]={"value":(x-2)**2,"unit":"K"}
    write(Path("result.json"), {"outputs":outputs,
                                "status":"succeeded","convergence":{"converged":True}})


def test_recovery(binary, work):
    profile = work/"test-profile.json"
    (work/"model.bin").write_text("deterministic y=2*x+3",encoding="ascii")
    cfg = {"version":1,"driver":{"kind":"generic"},"model_id":"analytic-root-test","solver_revision":"linear fixture v1",
           "executable":sys.executable,"model":"model.bin","inputs":{"x":"W"},"outputs":{"y":"degC"},
           "args":[str(Path(__file__).resolve()),"--test-solver",str(work)],"output_file":"result.json",
           "output_format":{"kind":"json"},"timeout_ms":30000,"cache":True}
    write(profile,cfg)
    for x in (4,14):
        subprocess.run([binary,"solver","evaluate","--profile",profile,"--workspace",work,"--parameters",json.dumps({"x":x})],
                       check=True,stdout=subprocess.DEVNULL)
    job={"kind":"operating_point","input":"x","output":"y","input_unit":"W","output_unit":"degC","target":23,
         "tolerance":1e-8,"x_tolerance":1e-10,"bounds":[1,20],"budget":4,"checkpoint":"checkpoint.json"}
    path=work/"job.json"
    write(path,job)
    args=[str(binary),"study","--job",str(path),"--workspace",str(work),"--profile",str(profile)]
    hold=work/"hold"; hold.touch()
    proc=subprocess.Popen(args,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    checkpoint=work/"checkpoint.json"
    try:
        wait_file(work/"started",proc)
        assert read(checkpoint)["attempts"][-1]["status"]=="pending"
        # Block the atomic rename after the verified external result is committed.
        # Restore the exact pre-commit snapshot that a terminated process would leave.
        saved=checkpoint.read_bytes()
        checkpoint.rename(work/"snapshot")
        checkpoint.mkdir();hold.unlink()
        _,err=proc.communicate(timeout=20)
        assert proc.returncode!=0,err
        assert (work/"checkpoint.json.receipts/0.json").is_file()
        checkpoint.rmdir();checkpoint.write_bytes(saved)
    finally:
        hold.unlink(missing_ok=True)
        if proc.poll() is None:proc.kill();proc.wait()
    report=run(binary,job,work,profile)
    assert report["confirmed"] and abs(report["operating_point"]["x"]-10)<1e-12
    assert [float(x) for x in (work/"calls").read_text().splitlines()]==[4,14,10]
    assert report["solver_calls"]==1 and report["requests"]==1
    assert {r["x"] for r in report["observations"] if r["source"]=="cached_archive"}=={4,14}
    assert [a["method"] for a in report["attempts"]]==["brent_dekker"]
    altered=dict(job,target=25)
    write(path,altered)
    mismatch=subprocess.run(args,capture_output=True)
    assert mismatch.returncode!=0 and b"settings changed" in mismatch.stderr
    # Fresh checkpoint plus a profile with no cache covers interruption and a failed solver.
    cfg["cache"]=False;write(profile,cfg)
    identity=json.loads(subprocess.check_output([binary,"solver","inspect","--profile",profile,"--workspace",work]))["identity"]
    job.update(checkpoint="interrupt.json",archive=[{"x":4,"value":11},{"x":14,"value":31}],archive_identity=identity)
    (work/"started").unlink();hold.touch();write(path,job)
    proc=subprocess.Popen(args,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    try:
        wait_file(work/"started",proc)
        if os.name!="nt":
            proc.send_signal(signal.SIGINT)
            out,_=proc.communicate(timeout=15)
            assert json.loads(out)["report"]["stop"]=="cancelled"
        else:
            proc.kill();proc.wait(timeout=15)
    finally:
        hold.unlink(missing_ok=True)
        if proc.poll() is None:proc.kill();proc.wait()
    fail=work/"fail";fail.touch()
    failed=run(binary,job,work,profile,codes=(1,))
    assert failed["stop"]=="solver_error" and failed["last_bracket"]==[4,14] and failed["attempts"][-1]["diagnostic"]
    fail.unlink()
    resumed=run(binary,job,work,profile)
    assert resumed["confirmed"] and resumed["attempts"][0]["status"] in ("interrupted","cancelled")
    branch_job = dict(job, checkpoint="intervals.json", target=23, budget=0,
                      archive=[{"x":x,"value":y} for x,y in [(2,19),(5,30),(10,15)]])
    before = run(binary,branch_job,work,profile,codes=(1,))
    assert before["stop"] == "select_interval" and before["intervals"] == [[2,5],[5,10]]
    branch_job["interval_index"] = 1
    chosen = run(binary,branch_job,work,profile,codes=(1,))
    assert chosen["stop"] == "budget" and 5 < chosen["next"]["x"] < 10
    gap=dict(job,excluded=[[1,3],[8,12],[18,20]],checkpoint="gap.json",budget=0)
    split=run(binary,gap,work,profile,codes=(1,))
    assert not split["intervals"] and split["next"]["method"].startswith("gp_")
    assert 3<split["next"]["x"]<18 and not 8<=split["next"]["x"]<=12
    local={"kind":"uncertainty","model":{"kind":"external","quantity":"y"},"max_evaluations":3,
           "analysis":{"kind":"local","bounds":{"x":[1,20]},"center":{"x":4},"step":.05}}
    response=run(binary,local,work,profile)
    assert response["solver_calls"]==3 and math.isclose(response["gradients"][0]["normalized"],8/11)
    (work/"pareto").touch()
    cfg.update(cache=True, outputs={"y":"degC","z":"K"})
    write(profile,cfg)
    adaptive=read(JOBS/"adaptive-pareto.json")
    del adaptive["benchmark"], adaptive["budget"]["max_memory_mib"]
    adaptive["problem"].update(constraints=[], objectives=[{"output":k,"goal":"minimize"} for k in ("y","z")])
    adaptive["budget"]["max_evaluations"]=7
    first=run(binary,adaptive,work,profile)
    assert first["successful_solver_calls"]==7 and first["cache_hits"]==0
    replay=run(binary,adaptive,work,profile)
    assert replay["observations"]==first["observations"] and replay["cache_hits"]==7 and replay["successful_solver_calls"]==0
    assert [a["cost_model_value"] for a in first["attempts"]]==[a["cost_model_value"] for a in replay["attempts"]]
    fail.touch()
    failed_adaptive=run(binary,dict(adaptive,seed=648),work,profile,codes=(1,))
    assert failed_adaptive["stop"]=="solver_error" and not failed_adaptive["confirmed_front"]
    assert failed_adaptive["attempts"][0]["wall_seconds"]>0
    fail.unlink()
    (work/"pareto").unlink()
    cfg.update(inputs={"x":"W","time":"s"}, outputs={"y":"degC"})
    write(profile,cfg)
    inverse={"kind":"calibrate","model":{"kind":"external","time_input":"time"},
             "parameters":{"x":{"bounds":[0,10],"initial":1}},"times":[0,1],"interpolation":"linear",
             "measurements":[{"output":"y","time":t,"value":11+t,"sigma":.1} for t in (.2,.7)],
             "settings":{"method":"gauss_newton","tolerance":1e-7,"max_iterations":4,"max_evaluations":20}}
    calibrated=run(binary,inverse,work,profile)
    assert abs(calibrated["estimates"]["x"]-4)<1e-8 and calibrated["solver_calls"]>0
    assert run(binary,inverse,work,profile)["solver_calls"]==0
    grids=read(JOBS/"mesh-convergence.json")
    grids.update(source={"kind":"external","input":"x","output":"y","fixed":{"time":0}},tolerance=.003)
    for level in grids["levels"]:
        level["control"]=level["spacing"]**2
    measured=run(binary,grids,work,profile)
    assert measured["selected"]["dofs"]==33 and measured["solver_calls"]==4
    cached=run(binary,grids,work,profile)
    assert cached["solver_calls"]==0 and cached["selected"]["cost"]==measured["selected"]["cost"]
    return {"source":"deterministic_external_test_solver","analytic_root":10,"observed_root":report["operating_point"]["x"],
            "reused_endpoints":[4,14],"calls_after_recovery":1,"checkpoint_collision_detected":True,
            "resume_after_interrupt":True,"failure_preserved_bracket":failed["last_bracket"]}


def verify(binary,work):
    data={}
    for target in [1000,1500]:
        report=run(binary,read(JOBS/f"tungsten-{target}.json"),work,codes=(1,))
        assert not report["confirmed"] and report["solver_calls"]==0 and report["requests"]==0
        if target==1000:
            assert report["intervals"]==[[9000,10400]] and 9000<report["next"]["x"]<10400
        else:
            assert report["nearest_above"] is None and report["stop"]=="missing_bracket"
        data[str(target)]={k:report[k] for k in ["stop","intervals","next","confirmed","requests","solver_calls"]}
    comp=run(binary,read(JOBS/"tungsten-compare.json"),work)
    for method in ["linear","quadratic","pchip","ordinary_gp","ahgp"]:
        assert comp["methods"][method]["interpolation"]["count"]==2
        assert comp["methods"][method]["extrapolation"]["count"]==1
    table=list(csv.DictReader((work/"results/tungsten-sweep.csv").open()))
    assert sum(r["source"]=="rounded_historical_comsol" for r in table)==6
    data["tungsten"]=comp["methods"]
    legacy_job=read(ROOT/"benchmarks/engineering-1.2/legacy-ahgp.json")
    legacy=run(binary,legacy_job,work)
    assert legacy["selected"]=={"method":"optimized","corrections":0}
    assert math.isclose(legacy["cv_rmse"],255.28485835705476,abs_tol=1e-7,rel_tol=0)
    assert math.isclose(math.sqrt(sum(p["error"]**2 for p in legacy["validation"])/5),legacy["cv_rmse"])
    data["legacy_cv_replay"]={k:legacy[k] for k in ("selected","cv_rmse","validation")}
    prior=read(JOBS/"physical-trend.json")
    methods=run(binary,prior,work)["methods"]
    assert methods["physical_trend_gp"]["all"]["rmse"]<methods["ordinary_gp"]["all"]["rmse"]
    data["physical_trend"]={m:methods[m]["all"] for m in ["ordinary_gp","physical_trend_gp"]}
    nsga=run(binary,read(JOBS/"nsga2.json"),work)
    front=nsga["front"];assert nsga["evaluations"]==400 and len(front)>=10
    for s in front:
        x=s["point"]["x"];assert s["feasible"] and .25<=x<=1.75 and s["violation"]==0
        assert math.isclose(s["outputs"]["f1"],x*x) and math.isclose(s["outputs"]["f2"],(x-2)**2)
    xs=sorted(p["point"]["x"] for p in front)
    gap=max(b-a for a,b in zip([.25]+xs,xs+[1.75]));assert gap<.20
    data["nsga2"]={"source":"analytic_constrained_schaffer","evaluations":400,"feasible_evaluations":nsga["feasible_evaluations"],
                   "front_size":len(front),"x_range":[xs[0],xs[-1]],"largest_parameter_gap":gap,"front":front}
    multi=read(JOBS/"tungsten-1000.json");multi.update(target=5,tolerance=0,bounds=[0,3],archive=[{"x":x,"value":y} for x,y in [(0,0),(1,8),(2,0),(3,8)]])
    assert run(binary,multi,work,codes=(1,))["stop"]=="select_interval"
    multi["interval_index"]=1
    narrow=run(binary,multi,work,codes=(1,))
    assert narrow["stop"]=="bracket_tolerance" and not narrow["confirmed"]
    multi["x_tolerance"]=1e-8
    assert 1<run(binary,multi,work,codes=(1,))["next"]["x"]<2
    data["recovery"]=test_recovery(binary,work)
    return data


if __name__=="__main__":
    if len(sys.argv)>1 and sys.argv[1]=="--test-solver":
        test_solver(Path(sys.argv[2]))
    else:
        ap=argparse.ArgumentParser(description=__doc__);ap.add_argument("--binary",required=True,type=Path);ap.add_argument("--output",type=Path)
        args=ap.parse_args()
        with tempfile.TemporaryDirectory(prefix="NTK Engineering (acceptance) ") as directory:
            result=verify(args.binary.resolve(),Path(directory))
        if args.output:write(args.output,result)
        print("PASS: archive targets, held-out errors, physical trend, constrained Pareto front and interrupted/resumed test solver")
