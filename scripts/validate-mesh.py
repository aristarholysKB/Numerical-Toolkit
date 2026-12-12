"""Check convergence assumptions and compare equal-DOF marking on manufactured Poisson data."""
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


def mean(f, a, b):
    return statistics.fmean(f(a+(b-a)*(i+.5)/64) for i in range(64))


def squared_error(u, a, b):
    def error(x):
        return (u(x)-u(a)-(u(b)-u(a))*(x-a)/(b-a))**2
    return (b-a)*mean(error, a, b)


def fixture(seed):
    rng = random.Random(seed)
    waves = [(rng.uniform(-1,1)/k, k*math.pi) for k in range(1,7)]
    def u(x):
        return sum(c*math.sin(k*x) for c,k in waves)
    def f(x):
        return sum(c*k*k*math.sin(k*x) for c,k in waves)
    h = 1/8
    slope = [(u((i+1)*h)-u(i*h))/h for i in range(8)]
    cells, features = [], []
    for i in range(8):
        a,b = i*h, (i+1)*h
        jump = math.sqrt(sum((slope[i]-slope[j])**2 for j in (i-1,i+1) if 0<=j<8))
        residual = math.sqrt(h*mean(lambda x:f(x)**2,a,b))
        cells.append(dict(bounds=[a,b], degree=1, jump=jump, residual=residual, dual_weight=1-a))
        features.append((h*residual, math.sqrt(h/2)*jump, h**1.5*abs(f((a+b)/2))))
    return u, cells, features


def verify(binary, work):
    def study(spec, success=True):
        job = work/"case.json"
        job.write_text(json.dumps(spec))
        proc = subprocess.run([binary, "study", "--job", job, "--workspace", work],
                              capture_output=True, timeout=30)
        assert (proc.returncode==0)==success, (spec, proc.stderr)
        return json.loads(proc.stdout)["report"] if proc.stdout else None

    case = json.loads((JOBS/"mesh-convergence.json").read_text())
    actual = study(case)
    verified = actual["selected"]
    absolute = abs(verified["value"] - 2/math.pi)
    fine = actual["diagnostics"][-1]["series"]["estimates"][0]
    assert verified["dofs"]==65 and absolute < fine["gci_fine_absolute"] <= case["tolerance"]
    assert abs(fine["observed_order"]-2)<.01
    assert study(dict(case,max_dofs=33),False)["selected"] is None
    study(dict(case,similar_grids=False),False)
    archived = dict(case, source=dict(kind="recorded",physics_id="test"),
                    levels=[dict(l,value=3+l["spacing"]**2,cost=10-i)
                            for i,l in enumerate(case["levels"])], minimize="cost", tolerance=.01)
    assert study(archived)["selected"]["dofs"]==129
    bad = copy.deepcopy(archived)
    for i,row in enumerate(bad["levels"]):
        row["value"] = 3+(-1)**i*row["spacing"]**2
    oscillating = study(bad,False)
    assert oscillating["selected"] is None and all("oscillates" in d["reason"] for d in oscillating["diagnostics"])
    adapted = json.loads((JOBS/"refine-mesh.json").read_text())
    assert {m["action"] for m in study(adapted)["marked"]}=={"h","p"}
    adapted["request"].update(mode="p",capabilities={"split":False,"max_degree":1})
    study(adapted,False)

    # Train a small, independent inverse-distance regression on other source fields.
    training = []
    for seed in range(24):
        u, cells, features = fixture(seed)
        training.extend((v,math.sqrt(squared_error(u,*c["bounds"]))) for v,c in zip(features,cells))
    def predict(x):
        near = sorted((math.dist(x,v),y) for v,y in training)[:5]
        return sum(y/(d+1e-10) for d,y in near)/sum(1/(d+1e-10) for d,_ in near)
    observations = []
    for seed in [42,91,130,211,513,610,811,934,1337,1510,1723,1907]:
        u, cells, features = fixture(seed)
        for policy in ["residual","goal","learned"]:
            indicator = {"kind":policy}
            if policy=="learned":
                indicator.update(model_id="knn5-24-fields",scores=list(map(predict,features)))
            spec = dict(kind="refine_mesh",request=dict(cells=cells, mode="h", max_dofs=13, bulk_fraction=1.,
                        capabilities=dict(split=True,max_degree=1), indicator=indicator))
            result = study(spec,False)
            assert result["dofs"]==13 and len(result["marked"])==4 and not result["target_reached"]
            error = math.sqrt(sum(squared_error(u,*c["bounds"]) for c in result["elements"]))
            observations.append(dict(seed=seed,policy=policy,dofs=13,l2_error=error,
                                     marked=[m["parent"] for m in result["marked"]]))
        uniform = math.sqrt(sum(squared_error(u,i/12,(i+1)/12) for i in range(12)))
        observations.append(dict(seed=seed,policy="uniform",dofs=13,l2_error=uniform))
    summary = {}
    for label in ["residual","goal","learned","uniform"]:
        vals = [r["l2_error"] for r in observations if r["policy"]==label]
        rng = random.Random(261)
        medians = sorted(statistics.median(rng.choices(vals,k=len(vals))) for _ in range(4000))
        summary[label] = dict(median=statistics.median(vals), minimum=min(vals),maximum=max(vals),
                              bootstrap_95=[medians[99],medians[3899]])
    print(verified, absolute, summary)
    return dict(version=subprocess.check_output([binary,"--version"],text=True).strip(),
                poisson=actual, exact=2/math.pi, abs_error=absolute, summary=summary, observations=observations)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    parser.add_argument("--output",type=Path)
    args=parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        evidence=verify(args.binary.resolve(),Path(temp))
    if args.output:
        args.output.parent.mkdir(exist_ok=True,parents=True)
        args.output.write_text(json.dumps(evidence,indent=2)+"\n")
