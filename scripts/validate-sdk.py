#!/usr/bin/env python3
"""Exercise the unpacked SDK and compare its reports to the CLI on the same host."""
import argparse
import ctypes
import json
import math
import os
import platform
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path


def compare_report(a, b, where):
    """Check all fields, preserving structure and allowing host floating-point roundoff."""
    if isinstance(a, dict):
        assert isinstance(b, dict) and a.keys() == b.keys(), where
        return max((compare_report(v, b[k], where + "." + k) for k, v in a.items()), default=0)
    if isinstance(a, list):
        assert isinstance(b, list) and len(a) == len(b), where
        return max((compare_report(x, y, where + f"[{i}]") for i, (x, y) in enumerate(zip(a, b))), default=0)
    if isinstance(a, float) or isinstance(b, float):
        assert math.isclose(a, b, rel_tol=1e-12, abs_tol=1e-12), (where, a, b)
        return abs(a - b)
    assert a == b, (where, a, b)
    return 0


def check(kit, client):
    sys.path.insert(0, str(kit / "sdk/python"))
    from ntk import NtkError, Toolkit

    lib = Toolkit()
    cli = kit / ("ntk-cli.exe" if os.name == "nt" else "ntk-cli")
    summary = {"cli": subprocess.check_output([str(cli), "--version"], text=True).strip(),
               "python": platform.python_version(), "study_kinds": [], "max_abs_report_difference": 0.0}
    jobs = kit / "examples/studies"
    cases = {"mesh-convergence": None, "refine-mesh": None, "calibrate": None, "discover": None, "uncertainty": None, "nsga2": None, "tungsten-compare": None, "ahgp": None, "kriging": None, "integrate": None, "interpolate": None, "approximate": None,
             "sensitivity": None, "convergence": None, "bayesian": "peak", "multi-fidelity": "peak",
             "optimize": "peak", "uniform": "peak", "adaptive": "peak", "design": "peak",
             "morris": "two-loads", "sobol-indices": "two-loads"}
    with tempfile.TemporaryDirectory(prefix="NTK SDK ") as scratch:
        work = Path(scratch) / "данные"
        work.mkdir()
        for name, adapter in cases.items():
            source = jobs / (name + ".json")
            job = json.loads(source.read_text(encoding="utf-8"))
            args = [str(cli), "study", "--job", str(source), "--workspace", str(work)]
            profile = None
            if adapter:
                path = kit / "adapters/generic" / adapter / "profile.json"
                args.extend(["--profile", str(path)])
                try:
                    profile = os.path.relpath(path, work)
                except ValueError:  # Windows drive roots can differ.
                    profile = str(path)
            sdk_report = lib.study(job, workspace=work, profile=profile)
            result = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=180)
            assert result.stdout, (name, result.stderr)
            assert sdk_report["complete"] == (result.returncode == 0), name
            error = compare_report(sdk_report["report"], json.loads(result.stdout), name)
            summary["max_abs_report_difference"] = max(summary["max_abs_report_difference"], error)
            summary["study_kinds"].append(job["kind"])
        heater_job = {
            "kind": "ahgp",
            "samples": [{"point": [x], "value": 20 + 12*x - 0.04*x*x} for x in (10, 30, 50, 70)],
            "queries": [[60]], "options": {"methods": ["global"]},
            "active": {"parameters": ["P"], "quantity": "T", "candidates": [[30], [60], [90]],
                       "target_rmse": 0.0, "max_new_evaluations": 1}}
        heater_profile = kit / "adapters/generic/profile.json"
        def active_report():
            result = lib.study(heater_job, workspace=work, profile=heater_profile)
            assert not result["complete"]
            report = result["report"]["report"]
            assert report["stop"] == "budget" and report["new_evaluations"] == 1
            evaluation, = report["evaluations"]
            x = evaluation["inputs"]["P"]["value"]
            assert x in (60, 90) and math.isclose(evaluation["outputs"]["T"]["value"], 20 + 12*x - 0.04*x*x)
            return evaluation
        assert active_report()["metadata"]["cache"] == "miss"
        assert active_report()["metadata"]["cache"] == "hit"
        summary["active_budget_and_cache_verified"] = True
        operating = json.loads((jobs / "operating-point.json").read_text(encoding="utf-8"))
        operating_work = work / "operating"
        def operating_report():
            answer = lib.study(operating, workspace=operating_work, profile=heater_profile)
            assert answer["complete"]
            return answer["report"]["report"]
        first = operating_report()
        assert first["confirmed"] and abs(first["operating_point"]["value"] - operating["target"]) <= operating["tolerance"]
        assert first["solver_calls"] > 0 and operating_report()["attempts"] == first["attempts"]
        summary["study_kinds"].append("operating_point")
        peak = kit / "adapters/generic/peak/profile.json"
        short = json.loads((jobs / "optimize.json").read_text())
        short["options"]["max_evaluations"] = 2
        limited = lib.study(short, workspace=work, profile=peak)
        assert not limited["complete"] and limited["report"]["report"]["evaluations"] == 2

    step = lib.root_start("brent_dekker", [1, 2])
    while step["next"] is not None:
        x = step["next"]
        step = lib.root_tell(json.loads(json.dumps(step["state"])), x, x*x - 2)
    root = step["report"]
    assert abs(root["root"] - math.sqrt(2)) < 1e-8
    summary["sqrt2"] = {name: root[name] for name in ["root", "residual", "evaluations", "stop_reason"]}
    try:
        lib.execute({"version": 2, "op": "study", "job": {}})
    except NtkError as e:
        assert e.code == "unsupported_version"
    else:
        raise AssertionError("unsupported request was accepted")

    # Direct C calls cover null input, invalid UTF-8, concurrent ownership and freeing NULL.
    native = lib._lib
    native.ntk_free_v1(None)
    ptrs = [native.ntk_execute_v1(data, size) for data, size in [(None, 0), (b"\xff", 1)]]
    try:
        assert all(ptrs) and ptrs[0] != ptrs[1]
        assert all(json.loads(ctypes.string_at(p))["error"]["code"] == "invalid_request" for p in ptrs)
    finally:
        for p in ptrs:
            native.ntk_free_v1(p)
    def integrate(i):
        result = lib.study({"kind": "integrate", "method": "trapezoid", "nodes": [[0, 0], [1, i]]})
        return result["report"]["report"]["integral"]
    with ThreadPoolExecutor(max_workers=4) as pool:
        assert list(pool.map(integrate, range(64))) == [i / 2 for i in range(64)]
    summary["parallel_calls"] = 64
    if client:
        value = json.loads(subprocess.check_output([str(client)]))
        assert value["ok"] and math.isclose(value["result"]["report"]["report"]["integral"], 8/3,
                                             rel_tol=0, abs_tol=1e-14)
        summary["c_integral"] = value["result"]["report"]["report"]["integral"]
    return summary


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kit", required=True, type=Path)
    parser.add_argument("--c-client", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = check(args.kit.resolve(), args.c_client.resolve() if args.c_client else None)
    text = json.dumps(result, indent=2, allow_nan=False) + "\n"
    if args.output:
        args.output.write_text(text, encoding="utf-8")
    print(text, end="")
