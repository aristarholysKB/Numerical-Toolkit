"""Compare ordered GP predictions against the previous portable engine at fixed work."""
import json
import math
from pathlib import Path
import random
import statistics
import subprocess
import sys
import tempfile
import time


def evaluate(exe, job, root, success=True):
    path = root / "gp.json"
    path.write_text(json.dumps(job))
    start = time.perf_counter_ns()
    run = subprocess.run([exe, "study", "--job", path, "--workspace", root],
                         capture_output=True, timeout=90)
    elapsed = (time.perf_counter_ns() - start) / 1e6
    assert (run.returncode == 0) == success, run.stderr
    if success:
        return elapsed, json.loads(run.stdout)["report"]["predictions"]


def paired_interval(rows, method):
    """Bootstrap the median change across seeds, keeping each pair intact."""
    rng = random.Random(901)
    delta = [r["median_ms"][method] - r["median_ms"]["baseline"] for r in rows]
    samples = sorted(statistics.median(rng.choices(delta, k=len(delta))) for _ in range(2000))
    return {"median_change_ms":statistics.median(delta), "bootstrap_95_ms":[samples[49],samples[1949]]}


def run(old, new):
    hw = json.loads(subprocess.check_output([new, "hardware"]))
    rows = []
    for n in (32, 128, 512):
        for seed in (17, 91, 513):
            with tempfile.TemporaryDirectory() as work:
                root = Path(work)
                rng = random.Random(seed)
                points = [[rng.random(), rng.random()] for _ in range(n)]
                outputs = [math.sin(3*x) + y*y for x,y in points]
                job = dict(kind="gaussian_process",
                           samples=[dict(point=p, value=y) for p,y in zip(points, outputs)],
                           kernel=dict(length_scales=[0.1, 0.1], signal_variance=1, noise_variance=1e-5),
                           queries=[[rng.random(), rng.random()] for _ in range(512)])
                tuned = dict(job, prediction={"autotune": True, "workers": 4})
                tuning_ms, first = evaluate(new, tuned, root)
                record, = (root/"tuning").glob("*.json")
                plan = json.loads(record.read_text())
                stamp = record.stat().st_mtime_ns
                runs = {"baseline": (old, job), "serial": (new, job), "tuned": (new, tuned)}
                timings = {name: [] for name in runs}
                errors = {}
                for repeat in range(3):
                    order = list(runs)
                    rng.shuffle(order)
                    for name in order:
                        milliseconds, result = evaluate(*runs[name], root)
                        timings[name].append(milliseconds)
                        if name == "baseline":
                            errors = {key: max(abs(a[key]-b[key]) for a,b in zip(result,first,strict=True))
                                      for key in ["mean","std_dev"]}
                            assert max(errors.values()) < 1e-9, errors
                        else:
                            assert result == first
                assert record.stat().st_mtime_ns == stamp
                evaluate(new, dict(job, prediction={"workers": 0}), root, False)
                if n == 512:
                    evaluate(new, dict(job, prediction={"memory_mib": 1}), root, False)
                rows.append(dict(training=n, queries=512, seed=seed, max_abs_difference=errors,
                                 selected=plan["selected"], first_ms=tuning_ms, raw_ms=timings,
                                 median_ms={k: statistics.median(v) for k,v in timings.items()}))
    intervals = {n: {method: paired_interval([r for r in rows if r["training"]==n], method)
                     for method in ["serial","tuned"]} for n in (32,128,512)}
    return dict(cpu=hw.get("cpu", {}).get("model"), available_threads=hw["available_threads"], arch=hw["arch"],
                paired_by_training_count=intervals,
                versions=[subprocess.check_output([e,"--version"],text=True).strip() for e in [old,new]],
                rows=rows)


if __name__ == "__main__":
    print(json.dumps(run(*sys.argv[1:]),indent=2,allow_nan=False))
