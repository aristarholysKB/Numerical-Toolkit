"""Paired cold and warm synthetic heater runs using two unpacked NTK kits."""
import argparse
import hashlib
import json
import platform
import random
import statistics
import subprocess
import tempfile
import time
from pathlib import Path


def trial(kit, parameters):
    binary = kit / ("ntk-cli.exe" if platform.system() == "Windows" else "ntk-cli")
    profile = kit / "adapters/generic/profile.json"
    cold, warm, errors = [], [], []
    with tempfile.TemporaryDirectory() as work:
        for power in parameters:
            args = [binary, "solver", "evaluate", "--parameters", json.dumps({"P": power}),
                    "--profile", profile, "--workspace", work]
            for label, series in [("miss", cold), ("hit", warm)]:
                start = time.perf_counter_ns()
                result = json.loads(subprocess.check_output(args))
                series.append((time.perf_counter_ns() - start) / 1e6)
                assert result["metadata"]["cache"] == label
                errors.append(abs(result["outputs"]["T"]["value"] - (20 + 12*power - 0.04*power**2)))
        assert len(list(Path(work).glob("runs/*/execution.json"))) == len(parameters)
    assert max(errors) < 1e-10
    return dict(binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                version=subprocess.check_output([binary, "--version"], text=True).strip(),
                max_absolute_error_degC=max(errors), launches=len(cold), cache_hits=len(warm),
                cold_ms=cold, cached_ms=warm, median_cold_ms=statistics.median(cold),
                median_cached_ms=statistics.median(warm))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("current", type=Path)
    args = parser.parse_args()
    seeds = [17, 91, 513]
    points = []
    for seed in seeds:
        rng = random.Random(seed)
        points.extend(rng.uniform(1, 100) for _ in range(5))
    result = dict(platform=platform.platform(), machine=platform.machine(),
                  seeds=seeds, powers_kW=points, baseline=trial(args.baseline.resolve(), points),
                  current=trial(args.current.resolve(), points))
    print(json.dumps(result, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
