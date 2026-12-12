"""Equal-call comparisons on the constrained analytic Schaffer front."""
import argparse
import json
import math
from pathlib import Path
import random
import statistics
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SEEDS = [17, 91, 130, 513, 610, 811, 934, 1337]


def metrics(report):
    rows = report["observations"]
    xs = [r["point"]["x"] for r in rows]
    feasible = sorted(x for x in xs if .25 <= x <= 1.75)
    assert all(0 <= x <= 2 for x in xs)
    assert len(set(xs)) == len(xs) == 10 and report["stop"] == "max_evaluations"
    assert sorted(r["point"]["x"] for r in report["confirmed_front"]) == feasible
    assert feasible
    last_y = 5
    volume = 0
    points = []
    for x in feasible:
        a, b = x*x, (x-2)**2
        volume += (5-a)*(last_y-b)
        last_y = b
        points.append((a, b))
    # Uniform spacing of the parameter on the exact feasible arc.
    reference = [.25 + 1.5*i/1000 for i in range(1001)]
    igd = statistics.fmean(min(math.dist((x*x, (x-2)**2), p) for p in points) for x in reference)
    return dict(hypervolume=volume, igd=igd, work=sum(1+x for x in xs), x=xs,
                verified=len(xs), feasible=len(feasible), failed=len(report["attempts"])-len(xs))


def summarize(values):
    rng = random.Random(261)
    medians = sorted(statistics.median(rng.choices(values, k=len(values))) for _ in range(4000))
    return dict(median=statistics.median(values), minimum=min(values), maximum=max(values),
                bootstrap_median_95=[medians[99], medians[3899]])


def benchmark(binary):
    job = json.loads((ROOT/"examples/studies/adaptive-pareto.json").read_text())
    settings = job["acquisition"]["hybrid"]
    policies = {"hybrid": job["acquisition"], "ei": "expected_improvement",
                "distance": "space_filling", "no_cost": {"hybrid": dict(settings, alpha=0)}}
    for i, name in enumerate(["sd", "curvature", "local_error", "ei"]):
        weights = [1]*4
        weights[i] = 0
        policies["without_"+name] = {"hybrid": dict(settings, weights=weights)}
    results = {}
    with tempfile.TemporaryDirectory() as work:
        path = Path(work)/"case.json"
        for name, acquisition in policies.items():
            runs = []
            for seed in SEEDS:
                path.write_text(json.dumps(dict(job, seed=seed, acquisition=acquisition)))
                result = subprocess.run([binary, "study", "--job", path, "--workspace", work],
                                        capture_output=True, check=True, timeout=60)
                run = dict(seed=seed, **metrics(json.loads(result.stdout)["report"]))
                if name != "hybrid":
                    assert run["x"][:6] == results["hybrid"]["runs"][len(runs)]["x"][:6]
                runs.append(run)
            summary = {k: summarize([r[k] for r in runs]) for k in ["hypervolume", "igd", "work"]}
            results[name] = dict(acquisition=acquisition, summary=summary, runs=runs)
            print(name, *(round(summary[k]["median"], 6) for k in summary))
    return dict(version=subprocess.check_output([binary, "--version"], text=True).strip(),
                model="synthetic Schaffer", job=job, reference=[5, 5], igd_points=1001, results=results)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    evidence = benchmark(args.binary.resolve())
    if args.output:
        args.output.parent.mkdir(exist_ok=True, parents=True)
        args.output.write_text(json.dumps(evidence, indent=2, allow_nan=False)+"\n")
