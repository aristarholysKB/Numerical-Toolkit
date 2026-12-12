"""Validate fidelity transfer, acquisition, file-based mesh adaptation and deterministic Pareto replay."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import random
import statistics
import subprocess
import tempfile

ROOT=Path(__file__).resolve().parents[1]


def samples(xs,func):
    return [dict(point=[x],value=func(x)) for x in xs]


def verify(binary, output):
    binary=Path(binary).resolve()
    measurements=[]
    with tempfile.TemporaryDirectory() as tmp:
        workspace=Path(tmp)
        def study(job,ok=True):
            path=workspace/"job.json"
            path.write_text(json.dumps(job),encoding="utf-8")
            proc=subprocess.run([binary,"study","--job",path,"--workspace",workspace],
                                capture_output=True,timeout=45)
            assert (proc.returncode==0)==ok,(job,proc.stderr)
            return json.loads(proc.stdout)["report"] if ok else None

        job=json.loads((ROOT/"examples/studies/adaptive-pareto.json").read_text())
        result=study(job)
        rows=result["observations"]
        assert study(job)["rounds"]==result["rounds"]
        assert len(rows)==len({r["point"]["x"] for r in rows})==job["budget"]["max_evaluations"]
        assert result["confirmed_front"]==[r for r in rows if .25<=r["point"]["x"]<=1.75]
        for i,r in enumerate(result["rounds"],job["initial"]):
            assert r["trained_on"]==i and r["surrogate_evaluations"]==job["surrogate_evaluations"]
            assert r["proposal"]["point"]==[rows[i]["point"]["x"]]
            assert "predicted_front" in r
        for key in ["target_accuracy","target_uncertainty","target_improvement"]:
            early=study(dict(job,budget=dict(job["budget"],**{key:100.})))
            assert early["stop"]==key and len(early["observations"])==job["initial"]
        assert study(dict(job,min_distance=2))["stop"]=="no_distinct_candidate"
        for key in ["max_wall_ms","max_memory_mib","max_concurrent_jobs"]:
            study(dict(job,budget=dict(job["budget"],**{key:0})),ok=False)
        for weights in [[0]*4,[1,1,-1,1]]:
            study(dict(job,acquisition={"hybrid":dict(weights=weights,alpha=1,epsilon=1e-8)}),ok=False)

        fn=lambda x: math.sin(7*x)+.3*x
        for seed in [18,130]:
            rng=random.Random(seed)
            truth=[rng.random() for _ in range(61)]
            dense=[i/40 for i in range(41)]
            high=[0,1]+[rng.random() for _ in range(7)]
            mid=[0,1]+[rng.random() for _ in range(13)]
            for label,low in [("correlated",lambda x: .6*fn(x)+.4*x),("constant",lambda x:1.)]:
                levels=[dict(name="low",cost=1,samples=samples(dense,low)),
                        dict(name="middle",cost=4,samples=samples(mid,lambda x: .9*fn(x)+.1*x)),
                        dict(name="high",cost=12,samples=samples(high,fn))]
                result=study(dict(kind="fidelity_gp",levels=levels,queries=[[x] for x in truth]))
                if label=="constant": assert not result["levels"][1]["transfer"]
                assert result["levels"][1]["shared_with_previous"]==2
                assert result["next"]["variance_per_cost"]>0 and result["next"]["point"][0] in truth
                both=[dict(level,physics_id="test") for level in levels]
                assert study(dict(kind="fidelity_gp",levels=both,queries=[[0],[1]]))["next"] is None
                both[0]["physics_id"]="different"
                study(dict(kind="fidelity_gp",levels=both,queries=[[.5]]),ok=False)
                assert all(x["prediction"]["std_dev"]>=0 for x in result["predictions"])
                assert all(x["proposed_fidelity"] in ("low","middle","high") for x in result["predictions"])
                base=study(dict(kind="ahgp",samples=levels[-1]["samples"],queries=[[x] for x in truth],
                                options={"methods":["global"],"shape":{"kind":"matern52"}}))
                rms=lambda pred:math.sqrt(statistics.mean((p-fn(x))**2 for p,x in zip(pred,truth)))
                measurements.append(dict(case="fidelity_"+label,seed=seed,low_calls=41,middle_calls=15,high_calls=9,
                    test_count=len(truth),rmse=rms([e["prediction"]["mean"] for e in result["predictions"]]),
                    independent_rmse=rms([e["mean"] for e in base["predictions"]]),levels=result["levels"]))
            candidates=[{"point":[i/50],"cost":1 if i<=25 else 8} for i in range(1,50)]
            for policy in ("uniform_cost","declared_cost","space_filling"):
                data=samples([0,.27,.54,.79,1],fn)
                cost=0
                for _ in range(3):
                    pool=candidates if policy=="declared_cost" else [dict(c,cost=1) for c in candidates]
                    r=study(dict(kind="recommend",samples=data,bounds=[[0,1]],candidates=pool,
                         acquisition="space_filling" if policy=="space_filling" else "max_variance",
                         batch=2,min_distance=.02))
                    pts=[p["point"][0] for p in r["proposals"]]
                    assert len(pts)==2 and abs(pts[0]-pts[1])>=.02 and r["solver_calls"]==0
                    data.extend(samples(pts,fn))
                    cost+=sum(1 if p<=.5 else 8 for p in pts)
                final=study(dict(kind="ahgp",samples=data,options={"methods":["global"]},queries=[[x] for x in truth]))
                measurements.append(dict(case=policy,seed=seed,train_calls=len(data),incremental_cost=cost,
                    test_count=len(truth),rmse=rms([p["mean"] for p in final["predictions"]])))
        common=dict(kind="recommend",samples=samples([0,.25,.5,.75,1],fn),bounds=[[0,1]],
                    constraints=[dict(samples=samples([0,.25,.5,.75,1],lambda x:x),upper=.55)],
                    design="latin_hypercube",candidate_count=37,seed=7,trust_box=[[.1,.7]],batch=2,min_distance=.01)
        for acq in ("expected_improvement","probability_of_improvement","upper_confidence_bound",
                    "lower_confidence_bound","max_variance","space_filling","local_error","curvature"):
            report=study(dict(common,acquisition=acq))
            assert all(.1<=p["point"][0]<=.7 and 0<=p["feasibility"]<=1 and math.isfinite(p["utility_per_cost"])
                       for p in report["proposals"])
        study(dict(common,trust_box=[[-.2,.7]]),ok=False)
        path=workspace/"mesh.json"
        path.write_text(json.dumps(dict(nodes=[0,.2,.4,.7,1],indicators=[.1,.1,2,2])))
        req=dict(source=dict(file="mesh.json",format="ntk-line-v1",length_unit="m",
                 sha256=hashlib.sha256(path.read_bytes()).hexdigest()),geometry_parameters={},
                 target_size=dict(value=.2,unit="m"),max_elements=20)
        result=study(dict(kind="adapt_line_mesh",request=req))
        mesh=Path(result["mesh"]["file"])
        assert hashlib.sha256(mesh.read_bytes()).hexdigest()==result["mesh"]["sha256"]
        nodes=json.loads(mesh.read_bytes())["nodes"]
        assert nodes[:2]==[0,.4] and nodes[-1]==1 and result["after"]["elements"]>result["before"]["elements"]
        study(dict(kind="adapt_line_mesh",request=dict(req,max_elements=2)),ok=False)
        study(dict(kind="adapt_line_mesh",request=dict(req,source=dict(req["source"],sha256="0"*64))),ok=False)
        pareto=json.loads((ROOT/"examples/studies/nsga2.json").read_text())
        pareto.update(checkpoint="replay",population=8,budget=24)
        pareto["problem"]["variables"]["x"]["integer"]=True
        first=study(pareto); second=study(pareto)
        assert 0<second["replayed_receipts"]==first["unique_points"]<24 and first["front"]==second["front"]
        assert first["duplicate_proposals"]+first["unique_points"]==24
        generation=workspace/"pareto/replay/generation.json"
        saved=json.loads(generation.read_bytes())
        assert saved["evaluations"]==saved["budget"]==24 and len(saved["population"])==8
        generation.write_text(json.dumps(dict(saved,chacha12_word_position=0)))
        study(pareto,ok=False)
        generation.write_text(json.dumps(saved))
        study(dict(pareto,seed=19),ok=False)
        (workspace/"pareto/replay/0.json").write_text("{}")
        study(pareto,ok=False)
    if output:
        Path(output).write_text(json.dumps(measurements,indent=2,allow_nan=False)+"\n")
    print("Fidelity, acquisitions, constraints, trust box, mesh and Pareto replay passed.")


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary");parser.add_argument("--output")
    args=parser.parse_args()
    verify(args.binary,args.output)
