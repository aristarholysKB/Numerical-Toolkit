"""Evaluate the Rust fixed-budget panel, surrogate holdouts and manufactured fields."""
import argparse
import json
import math
from pathlib import Path
import platform
import statistics
import subprocess
import sys
import time

import numpy as np
import scipy
from scipy import sparse
from scipy.sparse.linalg import spsolve

SEEDS = [17, 91, 130, 513, 610, 811, 934, 1337]


def summarize(values):
    rng = np.random.default_rng(261)
    resampled = rng.choice(values, (4000, len(values)), replace=True)
    lo, hi = np.quantile(np.median(resampled, axis=1), [.025, .975])
    return {"median": statistics.median(values), "minimum": min(values), "maximum": max(values),
            "bootstrap_median_95": [float(lo), float(hi)]}


def optimization(binary):
    rows = [json.loads(row) for row in subprocess.check_output([binary], text=True).splitlines()]
    names = sorted({row["function"] for row in rows})
    assert len(names) == 11 and all(row["evaluations"] == 256 for row in rows)
    stats = {}
    for name in names:
        subset = [r for r in rows if r["function"] == name]
        assert [r["seed"] for r in subset] == SEEDS
        stats[name] = {}
        for alg, metrics in subset[0].items():
            if isinstance(metrics, dict):
                stats[name][alg] = {m: summarize([r[alg][m] for r in subset]) for m in metrics}
    return {"runs": rows, "summary": stats}


def forrester(x):
    return (6*x - 2)**2 * np.sin(12*x - 4)


def ishigami(x):
    a, b, c = (2*x-1) * np.pi
    return np.sin(a) + 7*np.sin(b)**2 + .1*c**4*np.sin(a)


def friedman(x):
    a, b, c, d, e = x
    return 10*np.sin(np.pi*a*b) + 20*(c-.5)**2 + 10*d + 5*e


def surrogates(study):
    cases = {"forrester": (1, lambda x: forrester(x[0])),
             "ishigami": (3, ishigami), "friedman1": (5, friedman),
             "heteroscedastic": (1, lambda x: np.sin(2*np.pi*x[0])),
             "jump": (1, lambda x: x[0] + (x[0] >= .43)),
             "multifidelity": (1, lambda x: forrester(x[0]))}
    result = {}
    panels = [(name, "multifidelity" if name == "multifidelity" else "global") for name in cases]
    panels += [(name, "optimized") for name in cases if name != "multifidelity"]
    for name, method in panels:
        dimensions, f = cases[name]
        runs = []
        for seed in SEEDS:
            rng = np.random.default_rng(seed)
            x, q = rng.random((24, dimensions)), rng.random((128, dimensions))
            y = f(x.T)
            target = f(q.T)
            if name == "heteroscedastic":
                y += rng.normal(0, .01 + .2*x[:, 0])
            spec = dict(kind="ahgp", queries=q.tolist(), options=dict(methods=[method]),
                        samples=[dict(point=p.tolist(), value=float(v)) for p, v in zip(x, y)])
            if name == "multifidelity":
                low = rng.random(48)
                spec["low"] = [dict(point=[float(u)], value=float(.5*forrester(u)+10*(u-.5)-5))
                               for u in low]
            # Independent observation batches for split-conformal calibration and scoring.
            calibration = rng.random((64, dimensions))
            cy = f(calibration.T)
            observed = target.copy()
            if name == "heteroscedastic":
                cy += rng.normal(0, .01 + .2*calibration[:, 0])
                observed += rng.normal(0, .01 + .2*q[:, 0])
            spec["calibration"] = [dict(point=p.tolist(), value=float(v))
                                   for p, v in zip(calibration, cy)]
            spec["verification"] = [dict(point=p.tolist(), value=float(v))
                                    for p, v in zip(q, observed)]
            report = study(spec)
            predictions = report["predictions"]
            intervals = np.array([p["calibrated_95"] for p in predictions])
            hit = np.mean((observed >= intervals[:, 0]) & (observed <= intervals[:, 1]))
            assert report["verification"]["calibrated_coverage"] == hit
            mean = np.array([p["mean"] for p in predictions])
            sd = np.array([p["std_dev"] for p in predictions])
            error = mean - target
            assert np.isfinite(error).all() and (sd >= 0).all()
            runs.append(dict(seed=seed, rmse=float(np.sqrt(np.mean(error**2))),
                             mae=float(np.mean(abs(error))), maximum_error=float(max(abs(error))),
                             r2=float(1 - sum(error**2)/sum((target-target.mean())**2)),
                             nominal_latent_coverage=float(np.mean(abs(error) <= 1.96*sd)),
                             nominal_observation_coverage=report["verification"]["nominal_observation_coverage"],
                             calibrated_observation_coverage=float(hit),
                             calibrated_width=report["verification"]["calibrated_width"]))
        key = name + "_optimized" if method == "optimized" else name
        result[key] = dict(method=method, high=24, calibration=64,
                           low=48 if name == "multifidelity" else 0, test=128,
                            runs=runs, summary={m: summarize([r[m] for r in runs])
                                                for m in runs[0] if m != "seed"})
    return result


def manufactured(study):
    # The NTK operation here is the integral of a field. SciPy supplies the sparse reference.
    cases = {}
    for n in (16, 32, 64):
        x = np.linspace(0., 1., n+1)
        a = sparse.diags([-1., 2., -1.], [-1, 0, 1], shape=(n-1, n-1), format="csc")*n**2
        laplace = np.zeros(n-1)
        laplace[-1] = n**2
        steady = spsolve(a, np.full(n-1, 2.))
        # One backward Euler step with exact modal amplitude of the discrete problem.
        dt = .1
        transient = spsolve(sparse.eye(n-1, format="csc")+dt*a, np.sin(np.pi*x[1:-1]))
        emissivity = .7
        coefficient = emissivity*5.670374419e-8
        elastic_strain = 200e6/210e9
        fields = {
            "steady_conduction": (np.r_[0., steady, 0.], 1/6),
            "laplace": (np.r_[0., spsolve(a, laplace), 1.], .5),
            "transient_backward_euler": (np.r_[0., transient, 0.], 2/np.pi/(1+dt*np.pi**2)),
            "radiation": (coefficient*((300+200*x)**4-300**4),
                          coefficient*((500**5-300**5)/1000-300**4)),
            "elastic_bar": (elastic_strain*x, elastic_strain/2),
            "induction_skin_loss": (np.exp(-8*x), (1-math.exp(-8))/8),
        }
        for rate in (.2, 1., 5.):
            fields[f"heat_exchange_{rate}"] = (np.exp(-rate*x), -math.expm1(-rate)/rate)
        for name, (y, exact) in fields.items():
            value = study(dict(kind="integrate", method="simpson",
                               nodes=np.column_stack((x, y)).tolist()))["integral"]
            cases.setdefault(name, []).append(dict(nodes=n+1, value=value, reference=exact,
                                                     absolute_error=abs(value-exact),
                                                     relative_error=abs(value/exact-1)))
    for name, records in cases.items():
        if name.startswith(("steady", "laplace", "elastic")):
            assert max(r["relative_error"] for r in records) < 1e-11
        else:
            assert records[-1]["relative_error"] < records[0]["relative_error"]
            records[-1]["observed_order"] = math.log2(records[-2]["absolute_error"] /
                                                      records[-1]["absolute_error"])
    return cases


def reference_systems(study, kit):
    # A nearly singular dense kernel matrix with known zero mean.
    x = np.linspace(0., 1., 18)
    q = np.linspace(.015, .985, 41)
    y = np.sin(2*x)
    cov = lambda u, v: np.exp(-.5*((u[:, None]-v)/.8)**2)
    k = cov(x, x)+1e-10*np.eye(len(x))
    reference = cov(q, x) @ np.linalg.solve(k, y)
    spec = dict(kind="gaussian_process",
                samples=[dict(point=[float(a)], value=float(b)) for a, b in zip(x, y)],
                kernel=dict(length_scales=[.8], signal_variance=1, noise_variance=1e-10, mean=0.),
                queries=q[:, None].tolist())
    gp = study(spec)
    error = max(abs(reference-np.array([p["mean"] for p in gp["predictions"]])))
    assert np.linalg.cond(k) > 1e10 and error < 1e-7
    # Compare NTK's tridiagonal FEM elimination against a second sparse solve of the same load.
    mesh = study(json.loads((kit/"examples/studies/mesh-convergence.json").read_text()))
    comparisons = []
    for row in mesh["levels"]:
        n = row["dofs"]-1
        a = sparse.diags([-1., 2., -1.], [-1, 0, 1], shape=(n-1, n-1), format="csc")
        rhs = np.zeros(n+1)
        for point in (.5-.5/math.sqrt(3), .5+.5/math.sqrt(3)):
            load = .5*(np.pi/n)**2*np.sin(np.pi*(np.arange(n)+point)/n)
            rhs[:-1] += (1-point)*load
            rhs[1:] += point*load
        integral = sum(spsolve(a, rhs[1:-1]))/n
        assert abs(row["value"]-integral) < 1e-12
        comparisons.append(dict(dofs=n+1, scipy_difference=abs(row["value"]-integral),
                                absolute_error=abs(row["value"]-2/math.pi)))
    return dict(gp_condition_number=float(np.linalg.cond(k)), maximum_gp_error=float(error),
                sparse_poisson=comparisons)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kit", required=True, type=Path)
    parser.add_argument("--example", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    kit = args.kit.resolve()
    sys.path.insert(0, str(kit/"sdk/python"))
    from ntk import Toolkit
    tk = Toolkit()

    def study(spec):
        result = tk.study(spec)
        assert result["complete"]
        return result["report"]["report"]

    start = time.monotonic()
    cpu = time.process_time()
    result = dict(platform=platform.system()+" "+platform.machine(), python=platform.python_version(),
                  numpy=np.__version__, scipy=scipy.__version__, seeds=SEEDS,
                  optimization=optimization(args.example), surrogates=surrogates(study),
                  engineering_integrals=manufactured(study), reference_systems=reference_systems(study, kit))
    result["wall_seconds"] = time.monotonic()-start
    result["driver_cpu_seconds"] = time.process_time()-cpu
    if sys.platform.startswith("linux"):
        import resource
        own = resource.getrusage(resource.RUSAGE_SELF)
        child = resource.getrusage(resource.RUSAGE_CHILDREN)
        result.update(driver_peak_rss_kib=own.ru_maxrss, example_peak_rss_kib=child.ru_maxrss,
                      example_cpu_seconds=child.ru_utime+child.ru_stime)
    args.output.parent.mkdir(exist_ok=True, parents=True)
    args.output.write_text(json.dumps(result, indent=2, allow_nan=False)+"\n", encoding="utf-8")
    print("Validated 88 matched optimization runs, 88 surrogate fits on 48 holdouts and 9 field integrals.")


if __name__ == "__main__":
    main()
