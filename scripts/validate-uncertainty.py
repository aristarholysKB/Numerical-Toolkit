"""Check exact moments, rank finite alternatives, and measure equal-budget integration errors."""
import argparse
import json
import math
from pathlib import Path
import random
import statistics
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
JOBS = ROOT/"examples/studies"
SEEDS = [17, 91, 130, 513, 610, 811, 934, 1337]
MEAN, VAR = 5/4, 55/144


def summary(values):
    rng = random.Random(261)
    dist = sorted(statistics.median(rng.choices(values, k=len(values))) for _ in range(4000))
    return dict(median=statistics.median(values), minimum=min(values), maximum=max(values),
                bootstrap_median_95=[dist[99], dist[3899]] if len(values)>1 else None)


def verify(binary, work):
    def study(spec, success=True):
        job = work/"job.json"
        job.write_text(json.dumps(spec))
        proc = subprocess.run([binary, "study", "--job", job, "--workspace", work],
                              capture_output=True, timeout=60)
        assert (proc.returncode == 0) == success, (proc.stderr, spec)
        return json.loads(proc.stdout)["report"] if success else None

    job = json.loads((JOBS/"uncertainty.json").read_text())
    spec = job["analysis"]
    study(dict(job, max_evaluations=511), False)
    result = study(job)
    assert result["selected"] == "reduced" and result["evaluations"] == 512
    assert not result["alternatives"]["nominal"]["feasible"]
    assert result["alternatives"]["reduced"]["feasible"]
    for objective in ["mean", {"mean_variance": {"penalty": 1}}, "worst_case", "quantile", "cvar"]:
        new = dict(spec, objective=objective, max_violation_probability=1.)
        assert study(dict(job, analysis=new))["selected"] == "reduced"
    for r in result["alternatives"].values():
        values = sorted(r["responses"], reverse=True)
        assert math.isclose(r["risk"]["cvar"], (sum(values[:12]) + .8*values[12])/12.8)
        assert math.isclose(r["risk"]["input_variance"], statistics.pvariance(values))
        assert r["risk"]["violation_probability"] == sum(x > 2 for x in values)/256
        assert r["surrogate_std_dev"] is None
    results = {}
    for method in ["random", "latin_hypercube", "sobol"]:
        runs = []
        for seed in SEEDS if method != "sobol" else [None]:
            run = study(dict(job, analysis=dict(spec, method=method, seed=seed)))
            data = run["alternatives"]["nominal"]
            pce, risk = data["pce"], data["risk"]
            assert abs(pce["mean"]-MEAN)<1e-12 and abs(pce["variance"]-VAR)<1e-12 and pce["fit_rmse"]<1e-12
            assert math.isclose(risk["mean"], statistics.fmean(
                p["x"]+p["y"]+p["x"]*p["y"] for p in run["inputs"]))
            runs.append(dict(seed=seed, mean_error=abs(risk["mean"]-MEAN),
                             variance_error=abs(risk["input_variance"]-VAR),
                             pce_mean_error=abs(pce["mean"]-MEAN), pce_variance_error=abs(pce["variance"]-VAR)))
        results[method] = dict(runs=runs, summary={k: summary([r[k] for r in runs]) for k in runs[0] if k!="seed"})
        print(method, results[method]["summary"]["mean_error"])
    # Distribution transforms at known midpoints of the deterministic Sobol design.
    transforms = [dict(kind="normal", mean=2, std_dev=3),
                  dict(kind="lognormal", log_mean=2, log_std_dev=3),
                  dict(kind="exponential", rate=2), dict(kind="triangular", lower=0, mode=1, upper=2)]
    target = statistics.NormalDist(2, 3).inv_cdf(.5/256)
    for dist, value in zip(transforms, [target, math.exp(target), -math.log1p(-.5/256)/2, math.sqrt(1/256)]):
        new = dict(spec, inputs=dict(spec["inputs"], x=dist), max_violation_probability=1., pce=False)
        actual = study(dict(job, analysis=new))["inputs"][0]["x"]
        assert math.isclose(actual, value, rel_tol=1e-12), (value, actual)

    job = json.loads((JOBS/"screening.json").read_text())
    report = study(job)
    assert report["evaluations"] == 4096
    for i, index in enumerate(report["indices"]):
        assert abs(index["first_order"]-27/55) < .005
        assert abs(index["total_order"]-28/55) < .005
        assert abs(report["interaction"][i]-1/55) < .005
        lo, hi = report["bootstrap_95"][i]["interaction"]
        assert lo < 1/55 < hi
    study(dict(job, analysis=dict(job["analysis"], independent=False)), False)
    bounds = job["analysis"]["bounds"]
    local = dict(kind="local", bounds=bounds, center=dict(x=.5, y=.5), step=1e-4)
    for grad in study(dict(job, analysis=local))["gradients"]:
        assert math.isclose(grad["normalized"], .6)
    morris = dict(kind="morris", bounds=bounds, trajectories=12, levels=4, seed=42)
    assert study(dict(job, analysis=morris))["evaluations"] == 36
    samples = [dict(point=[i/4, j/4], value=(i+j)/4) for i in range(5) for j in range(5)]
    gp = dict(kind="surrogate", samples=samples, options=dict(methods=["global"], trend="linear"))
    predicted = study(dict(job, model=gp, analysis=local))
    assert predicted["solver_calls"] == 0 and len(predicted["surrogate_std_dev"]) == 5
    assert all(abs(g["derivative"]-1)<1e-8 for g in predicted["gradients"])
    return dict(version=subprocess.check_output([binary, "--version"], text=True).strip(),
                model="x+y+xy", design="independent U(0,1)", draws_per_alternative=256,
                exact=dict(mean=MEAN, variance=VAR), results=results, sobol=report["indices"],
                interaction=report["interaction"], bootstrap_95=report["bootstrap_95"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        evidence = verify(args.binary.resolve(), Path(temp))
    if args.output:
        args.output.parent.mkdir(exist_ok=True, parents=True)
        args.output.write_text(json.dumps(evidence, indent=2, allow_nan=False)+"\n")
