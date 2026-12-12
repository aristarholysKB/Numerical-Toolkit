"""Check calibration against analytic cooling data and optional SciPy least squares."""
import argparse
import copy
import json
import math
from pathlib import Path
import random
import statistics
import subprocess
import tempfile

JOBS = Path(__file__).resolve().parents[1]/"examples/studies"
TRUTH = [20., 100., .5]


def benchmark(binary, work, scipy):
    def run(job, success=True):
        path = work/"job.json"
        path.write_text(json.dumps(job))
        proc = subprocess.run([binary, "study", "--job", path, "--workspace", work],
                              capture_output=True, timeout=60)
        if not success:
            assert proc.returncode != 0
            return
        assert proc.returncode == 0, (proc.stderr, proc.stdout[:600])
        return json.loads(proc.stdout)["report"]

    base = json.loads((JOBS/"calibrate.json").read_text())
    interpolation = {}
    for method in ["linear", "pchip", "natural_cubic"]:
        report = run(dict(base, interpolation=method))
        assert report["missing"] == 1 and report["fit"]["diagnostics"]["rank"] == 3
        assert max(abs(a-b) for a,b in zip(report["fit"]["estimates"], TRUTH)) < 1e-7
        interpolation[method] = dict(holdout_abs_error=abs(report["residuals"][-1]["error"]),
                                     training_weighted_rmse=report["training"]["weighted_rmse"],
                                     evaluations=report["evaluations"])
    assert interpolation["pchip"]["holdout_abs_error"] < interpolation["linear"]["holdout_abs_error"]
    corrupt = copy.deepcopy(base)
    corrupt["measurements"][-1]["time"] = -1
    run(corrupt, False)
    corrupt = copy.deepcopy(base)
    corrupt["measurements"][0]["sigma"] = 0
    run(corrupt, False)
    post = dict(base, settings=dict(base["settings"], max_evaluations=900, posterior=dict(
        seed=17, draws=400, burn_in=100, step=.001)))
    a = run(post)
    assert a["fit"]["posterior"] == run(post)["fit"]["posterior"]
    assert a["evaluations"] <= 900 and 0 < a["fit"]["posterior"]["acceptance"] < 1

    example = json.loads((JOBS/"discover.json").read_text())
    discovery = run(example)
    front = discovery["front"]
    assert all(a["complexity"]<b["complexity"] and a["cv_rmse"]>b["cv_rmse"] for a,b in zip(front,front[1:]))
    selected = front[discovery["selected_index"]]
    assert selected["cv_rmse"]<1e-11
    assert [t["coefficient_dimension"] for t in selected["terms"]] == example["allowed_coefficient_dimensions"]
    run(dict(example, allowed_coefficient_dimensions=[]), False)
    symbolic = dict(example, input_dimension=[0]*7, output_dimension=[0]*7, allowed_coefficient_dimensions=None,
                    nodes=[[x, 2+math.log(x)] for x in range(1,13)])
    reg = run(symbolic)
    assert any(t["function"]=="log" for t in reg["front"][reg["selected_index"]]["terms"])

    rows = []
    for seed in [17, 91, 130, 513, 610, 811, 934, 1337]:
        job = copy.deepcopy(base)
        rng = random.Random(seed)
        obs = [m for m in job["measurements"] if m["value"] is not None and not m.get("holdout")]
        for m in obs:
            m["value"] += rng.gauss(0, m["sigma"])
        for method in ["gauss_newton", "levenberg_marquardt"]:
            job["settings"].update(method=method, tolerance=1e-6, max_evaluations=256)
            r = run(job)
            assert r["evaluations"]<=256
            rows.append(dict(seed=seed, method=method, estimates=r["fit"]["estimates"],
                             evaluations=r["evaluations"], weighted_rmse=r["training"]["weighted_rmse"],
                             holdout_error=r["residuals"][-1]["error"]))
        if scipy:
            from scipy.optimize import least_squares
            calls = 0

            def residual(p):
                nonlocal calls
                calls += 1
                ambient, initial, rate = p
                result = []
                for m in obs:
                    delta = (initial-ambient)*math.exp(-rate*m["time"])
                    y = ambient+delta if m["output"]=="temperature" else -rate*delta
                    result.append((y-m["value"])/m["sigma"])
                return result
            reference = least_squares(residual, [18.,85.,.4], bounds=([0,55,.01],[50,150,2]),
                                      xtol=1e-12, ftol=1e-12, gtol=1e-12, max_nfev=64)
            assert calls<=256 and reference.success
            for row in rows[-2:]:
                errors = [abs(a-b) for a,b in zip(row["estimates"], reference.x)]
                row.update(scipy_abs_error=errors, scipy_calls=calls)
                assert max(errors)<1e-5, (row, reference.x)
    print(interpolation)
    summary = {}
    for method in ["gauss_newton", "levenberg_marquardt"]:
        data = [r for r in rows if r["method"]==method]
        values = [abs(r["estimates"][2]-TRUTH[2]) for r in data]
        rng = random.Random(261)
        dist = sorted(statistics.median(rng.choices(values,k=len(values))) for _ in range(4000))
        summary[method] = dict(median_rate_error=statistics.median(values), minimum=min(values), maximum=max(values),
                               bootstrap_median_95=[dist[99],dist[3899]],
                               median_calls=statistics.median(r["evaluations"] for r in data))
    print(summary)
    return dict(model="synthetic Newton cooling", truth=TRUTH, max_evaluations=256, summary=summary, cases=rows,
                interpolation=interpolation, discovery=discovery)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--scipy", action="store_true")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        evidence = benchmark(args.binary.resolve(), Path(temp), args.scipy)
    if args.output:
        args.output.parent.mkdir(exist_ok=True, parents=True)
        args.output.write_text(json.dumps(evidence, indent=2, allow_nan=False)+"\n")
