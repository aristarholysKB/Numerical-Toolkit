"""Exercise portable run control against a synthetic transient solver, including failure paths."""
import hashlib
import json
import os
import signal
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def write_json(path, obj):
    path = Path(path)
    temp = path.with_suffix(".temporary")
    temp.write_text(json.dumps(obj), encoding="utf-8-sig")
    temp.replace(path)


def read(path):
    return json.loads(Path(path).read_text(encoding="utf-8-sig"))


def wait_for(predicate):
    deadline = time.monotonic() + 15
    while not predicate():
        if time.monotonic() > deadline:
            raise TimeoutError("provider handshake timed out")
        time.sleep(0.01)


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def child(mode, *args):
    run = Path.cwd().name
    checkpoint = read("checkpoint.json")
    assert checkpoint["run_id"] == run
    if mode in ("geometry", "topology", "mesh"):
        body = dict(area_m2=2, volume_m3=3, centroid_m=[0, 0, 0], material="A",
                    adjacent=["Coolant"], boundaries=["flux" if mode != "topology" else "wall"])
        write_json("geometry.json", dict(run_id=run, selections={"Rod": body}))
        wait_for(Path("geometry.ok").exists)
        write_json("mesh.json", dict(run_id=run, model_valid=True, elements=20,
                                     min_quality=0.1 if mode == "mesh" else 0.9))
        wait_for(Path("mesh.ok").exists)
    if mode == "unresponsive":
        time.sleep(60)
    if args:
        assert args == ("resume.bin",) and Path(args[0]).read_bytes() == b"field at 0.25"
    elif mode in ("save", "budget"):
        Path("save-1.bin").write_bytes(b"field at 0.25")
        write_json("save.json", dict(run_id=run, solver_revision="fixture-1",
                                     model_sha256=digest("model.bin"), physical_seconds=0.25,
                                     file="save-1.bin", sha256=digest("save-1.bin")))
    with Path("progress.ndjson").open("w", encoding="utf-8") as stream:
        for i, t in enumerate([700, 401, 390, 402, 403 if mode == "hot" else 390]):
            row = dict(sequence=i, simulation_seconds=i/8, stage="transient",
                       iterations=i+1, fraction=i/5, residual=1/(i+1), confirmed=i > 0,
                       outputs={"T": {"value": t, "unit": "K"}},
                       resources={"gpu_percent": 25, "vram_bytes": 1000})
            stream.write(json.dumps(row) + "\n")
            stream.flush()
            time.sleep(0.025)
    if not args and mode in ("save", "hot", "budget", "interrupt") and checkpoint["mode"] == "start":
        wait_for(Path("stop.json").exists)
        print("stopped with a partial export", flush=True)
    data = "status,converged,T\nsucceeded,true,399\n"
    Path("result.csv").write_text(data, encoding="utf-8-sig")
    write_json("export.json", dict(run_id="old" if mode == "stale" else run,
               dataset="other" if mode == "dataset" else "dset1", expressions={"T": "maxop1(T)"},
               units={"T": "degC" if mode == "units" else "K"}, sha256=digest("result.csv")))


def run(binary):
    exe = str(Path(binary).resolve())
    with tempfile.TemporaryDirectory(prefix="NTK проверка ") as folder:
        root = Path(folder)
        model = root / "тест модели.bin"
        model.write_bytes(b"synthetic heat case")
        profile = root / "input.json"
        config = dict(version=1, driver={"kind": "generic"}, executable=sys.executable,
                      model_id="transient fixture", model=str(model), solver_revision="fixture-1",
                      inputs={"P": "W"}, outputs={"T": "K"}, timeout_ms=10000, cache=True,
                      output_format=dict(kind="table", delimiter=",", columns={"T": "T"},
                                         status_column="status", convergence_column="converged"),
                      output_file="result.csv",
                      export=dict(dataset="dset1", expressions={"T": "maxop1(T)"}),
                      physics=[dict(name="material", source="response", terms={"T": 1},
                                    unit="K", max=400, persistence=2, hysteresis=5)],
                      supervision=dict(grace_ms=500, recovery_args=["{{recovery}}"],
                                       study_tag="heat", solver_tag="sol"))
        conn = ["--workspace", str(root), "--profile", str(profile)]
        command = [exe, "solver"]
        evaluate = [*command, "evaluate", *conn, "--live", "--parameters", '{"P":5}']

        def configure(mode):
            config["args"] = [str(Path(__file__).resolve()), "--child", mode]
            write_json(profile, config)

        def invoke(args, success=True):
            result = subprocess.run(args, capture_output=True, timeout=20)
            assert (result.returncode == 0) == success, (args, result.stderr, result.stdout)
            return json.loads(result.stdout) if result.stdout else None

        def runs():
            return set(root.glob("runs/*"))

        def attempt(mode, expected, *args):
            configure(mode)
            before = runs()
            invoke([*evaluate, *args], expected == "completed")
            case, = runs() - before
            state = read(case / "checkpoint.json")
            assert state["state"] == expected, (state, (case / "stderr.log").read_text())
            result = read(case / "execution.json")
            assert (result["result"] is not None) == (expected == "completed")
            return case, state

        configure("save")
        with subprocess.Popen(evaluate, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
            wait_for(lambda: list(root.glob("runs/*/save.json")))
            case, = runs()
            path = case / "checkpoint.json"
            wait_for(lambda: read(path)["saved"] and read(path)["progress"]
                     and read(path)["progress"]["sequence"] == 4)
            snapshot = invoke([*command, "status", "--run", case])
            assert snapshot["saved"]["physical_seconds"] == 0.25
            assert snapshot["progress"]["simulation_seconds"] == 0.5
            assert snapshot["resources"]["gpu_percent"] == 25
            invoke([*command, "stop", "--run", case])
            _, stderr = proc.communicate(timeout=10)
            assert proc.returncode and b"Saved 0.25" in stderr
        assert read(path)["state"] == "recoverable" and not read(path)["forced"]
        assert read(case / "execution.json")["result"] is None
        recover = [*command, "recover", *conn, "--run", case]
        saved = case / "save-1.bin"
        saved.write_bytes(b"bad")
        invoke(recover, False)
        assert len(runs()) == 1
        saved.write_bytes(b"field at 0.25")
        original = config["solver_revision"]
        config["solver_revision"] = "incompatible"
        write_json(profile, config)
        invoke(recover, False)
        config["solver_revision"] = original
        configure("save")
        value = invoke(recover)
        assert value["outputs"]["T"]["value"] == 399
        assert invoke(recover) == value and len(runs()) == 2
        assert invoke(evaluate)["metadata"]["cache"] == "hit"
        assert read(Path(value["metadata"]["run_dir"]) / "checkpoint.json")["parent_run"] == case.name
        hot, state = attempt("hot", "invalid_physics")
        assert "material" in state["reason"] and not state["forced"]
        invoke([*command, "recover", *conn, "--run", hot], False)
        attempt("hot", "invalid_physics")
        for mode in ("stale", "dataset", "units"):
            attempt(mode, "failed")
        _, state = attempt("unresponsive", "timed_out", "--time-limit-ms", "400")
        assert state["forced"]
        if os.name == "posix":
            configure("interrupt")
            before = runs()
            with subprocess.Popen(evaluate, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
                wait_for(lambda: any((p / "progress.ndjson").exists() for p in runs() - before))
                proc.send_signal(signal.SIGINT)
                proc.communicate(timeout=10)
                assert proc.returncode
            case, = runs() - before
            assert read(case / "checkpoint.json")["state"] == "cancelled"
            restart = invoke([*command, "restart", *conn, "--run", case])
            assert read(Path(restart["metadata"]["run_dir"]) / "checkpoint.json")["mode"] == "restart"
        config["supervision"]["wall_budget_ms"] = 1500
        case, state = attempt("budget", "recoverable")
        assert "budget" in state["reason"] and state["remaining_ms"] == 0
        invoke([*command, "recover", *conn, "--run", case], False)
        del config["supervision"]["wall_budget_ms"]
        config["geometry"] = dict(min_quality=0.5, selections={"Rod": dict(
            area_m2=[1, 3], volume_m3=[2, 4], centroid_m=[[-1, 1]]*3, material="A",
            boundaries=["flux"], adjacent=["Coolant"])})
        attempt("geometry", "completed")
        for mode in ("mesh", "topology"):
            case, _ = attempt(mode, "failed")
            assert read(case / "execution.json")["status"] == "invalid_geometry"
            assert not (case / "mesh.ok").exists()
        assert model.read_bytes() == b"synthetic heat case"
        print("Verified recovery, stop, cache, physics, telemetry, budget, provenance and geometry.")


if __name__ == "__main__":
    if sys.argv[1] == "--child":
        child(*sys.argv[2:])
    else:
        run(sys.argv[1])
