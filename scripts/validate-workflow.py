"""Replay a portable workflow and compare the old and new study formats at fixed budgets."""
import argparse
import copy
import hashlib
import json
import math
import os
from pathlib import Path
import random
import statistics
import subprocess
import sys
import tempfile

SEEDS = [17, 91, 130, 513, 610, 811, 934, 1337]


def summarize(values):
    rng = random.Random(261)
    samples = sorted(statistics.median(rng.choices(values, k=len(values))) for _ in range(4000))
    return dict(median=statistics.median(values), minimum=min(values), maximum=max(values),
                bootstrap_median_95=[samples[99], samples[3899]])


def distance(front):
    points = [(row["outputs"]["f1"], row["outputs"]["f2"]) for row in front]
    assert points and all(row["feasible"] for row in front)
    reference = [.25 + 1.5 * i / 1000 for i in range(1001)]
    return statistics.fmean(min(math.dist((x*x, (x-2)**2), p) for p in points) for x in reference)


def verify(kit, work, baseline):
    sys.path.insert(0, str(kit / "sdk/python"))
    from ntk import NtkError, Toolkit

    tk = Toolkit()
    exe = "ntk-cli.exe" if os.name == "nt" else "ntk-cli"
    cli = kit / exe
    source = kit / "examples/studies/workflow.json"
    job = json.loads(source.read_text())
    actual = tk.workflow(job, workspace=work)
    via_cli = json.loads(subprocess.check_output([cli, "study", "--job", source, "--workspace", work]))
    assert via_cli["report"] == actual and actual["accepted"]
    assert actual["evaluations"] == 16 and actual["optimization"]["evaluations"] == 48
    assert len(actual["observations"]) == 10 and len(actual["confirmed_front"]) == 2
    checks = actual["confirmation"]
    for row in checks:
        x = row["evaluated"]["point"]["x"]
        assert .25 <= x <= 1.75
        assert row["evaluated"]["outputs"] == {"f1": x*x, "f2": (x-2)**2, "position": x}
    persisted = copy.deepcopy(job)
    persisted["stages"]["reporting"] = "checks"
    saved = tk.workflow(persisted, workspace=work)
    project = saved.pop("project")
    assert saved == actual
    for name, digest in project["artifacts"].items():
        assert hashlib.sha256((Path(project["directory"])/name).read_bytes()).hexdigest() == digest
    assert len(tk.project("checks", "list", workspace=work)["runs"]) == 1

    zero = dict(job, stages={"design": 6}, budget={"max_evaluations": 0},
                strategy={"design": "latin_hypercube"})
    planned = tk.workflow(zero)
    assert planned["evaluations"] == 0 and len(planned["design"]) == 6
    assert planned["strategy"]["reasons"]["design"] == "manual"
    heater = dict(job, problem={"parameters": {"P": {"unit": "kW", "bounds": [1, 100]}},
                                "observables": {"T": "degC"}, "evaluator": "external",
                                "objectives": [{"output": "T", "goal": "maximize"}]},
                  points=[{"P": 10}, {"P": 20}], stages={"evaluate": True},
                  budget={"max_evaluations": 2})
    profile = kit / "adapters/generic/profile.json"
    for field in ("budget", "unit"):
        bad = copy.deepcopy(heater)
        if field == "unit":
            bad["problem"]["observables"]["T"] = "K"
        else:
            bad["budget"]["max_evaluations"] = 1
        try:
            tk.workflow(bad, profile=profile, workspace=work)
        except NtkError as error:
            assert field in str(error), error
        else:
            raise AssertionError("invalid workflow accepted")
    first = tk.workflow(heater, workspace=work, profile=profile)
    second = tk.workflow(heater, workspace=work, profile=profile)
    assert first["external_launches"] == 2 and second["cache_hits"] == 2
    assert first["observations"] == second["observations"]
    assert first["measured_front"][0]["outputs"]["T"] == 244

    # Version 1.x applies its seed to NSGA-II. In the pipeline NSGA-II uses a dedicated stream.
    reference = json.loads((kit / "examples/studies/nsga2.json").read_text())
    reference.update(population=32, budget=48)
    reference["problem"]["variables"]["x"]["bounds"] = [0, 2]
    reference_job = work / "legacy.json"
    runs = []
    for seed in SEEDS:
        reference["seed"] = seed + 5000
        reference_job.write_text(json.dumps(reference))
        old = json.loads(subprocess.check_output([baseline or cli, "study", "--job", reference_job,
                                                  "--workspace", work]))["report"]
        new = tk.workflow(dict(job, seed=seed, stages={"optimization": 48},
                               budget={"max_evaluations": 48}), workspace=work)
        assert new["accepted"] and new["evaluations"] == old["evaluations"] == 48
        assert new["measured_front"] == old["front"]
        runs.append(dict(seed=seed, feasible_front=len(old["front"]), igd=distance(old["front"]),
                         identical_front=True))
    return dict(version="2.0.0", baseline="1.9.0" if baseline else "same-build nsga2",
                case="Constrained Schaffer, direct NSGA-II, population 32, 48 evaluations",
                runs=runs, igd=summarize([r["igd"] for r in runs]),
                full_workflow=dict(seed=job["seed"], evaluations=actual["evaluations"],
                                   predicted_search_queries=48, validation_points=len(checks),
                                   max_abs_error=max(r["max_abs_error"] for r in checks),
                                   exact_cli_sdk_match=True, heater_cache_hits=second["cache_hits"]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kit", required=True, type=Path)
    parser.add_argument("--baseline-1-9", type=Path, help="Path to a 1.9.0 ntk-cli")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        result = verify(args.kit.resolve(), Path(temp), args.baseline_1_9)
    if args.output:
        args.output.parent.mkdir(exist_ok=True, parents=True)
        args.output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result["igd"]))
