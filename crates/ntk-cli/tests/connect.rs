//! End-to-end batch protocol through an actual child executable and SQLite file.
use ntk_adapters::batch::BatchSolver;
use ntk_core::Solver;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
};

struct Case {
    dir: PathBuf,
    profile: PathBuf,
}
impl Case {
    fn new() -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "NTK профиль {} {}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let profile = dir.join("connection.json");
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../adapters/generic");
        fs::copy(examples.join("heater.json"), dir.join("heater.json")).unwrap();
        let mut config: Value =
            serde_json::from_slice(&fs::read(examples.join("profile.json")).unwrap()).unwrap();
        // A concurrent Cargo rebuild may replace its output between solver calls.
        let source = Path::new(env!("CARGO_BIN_EXE_ntk-cli"));
        let executable = dir.join(source.file_name().unwrap());
        if fs::hard_link(source, &executable).is_err() {
            fs::copy(source, &executable).unwrap();
        }
        config["executable"] = json!(executable);
        fs::write(&profile, serde_json::to_vec(&config).unwrap()).unwrap();
        Self { dir, profile }
    }
    fn config(&self) -> Value {
        serde_json::from_slice(&fs::read(&self.profile).unwrap()).unwrap()
    }
    fn set(&self, v: &Value) {
        fs::write(&self.profile, serde_json::to_vec(v).unwrap()).unwrap();
    }
    fn solver(&self, cancel: Arc<AtomicBool>) -> BatchSolver {
        BatchSolver::open(&self.profile, &self.dir, cancel).unwrap()
    }
    fn cli(&self, command: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ntk-cli"))
            .current_dir(&self.dir)
            .args([
                "solver",
                command,
                "--profile",
                "connection.json",
                "--workspace",
                ".",
            ])
            .args(args)
            .output()
            .unwrap()
    }
    fn success(&self, cmd: &str, args: &[&str]) -> Value {
        let o = self.cli(cmd, args);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn runs(&self) -> usize {
        fs::read_dir(self.dir.join("runs"))
            .map(|d| d.count())
            .unwrap_or_default()
    }
    #[cfg(unix)]
    fn script(&self, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = self.dir.join("external solver");
        fs::write(&path, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        let mut config = self.config();
        config["executable"] = json!(path);
        config["args"] = json!([]);
        self.set(&config);
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
fn flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}
fn params() -> BTreeMap<String, f64> {
    BTreeMap::from([("P".into(), 47.5)])
}
#[test]
fn controls_and_measured_ranges_guard_launch_and_cache() {
    let c = Case::new();
    let mut profile = c.config();
    profile["physics"] = json!([
        {"name":"rated input","source":"control","unit":"kW","terms":{"P":1},"positive":true,"max":60},
        {"name":"material range","source":"response","unit":"degC","terms":{"T":1},"max":450}
    ]);
    fs::write(&c.profile, format!("\u{feff}{profile}")).unwrap();
    let mut solver = c.solver(flag());
    assert!(solver.request(BTreeMap::from([("P".into(), 68.)])).is_err());
    assert_eq!(c.runs(), 0);
    let request = solver.request(params()).unwrap();
    for _ in 0..2 {
        let err = solver.evaluate(&request).unwrap_err();
        assert!(err.to_string().contains("material range"), "{err}");
    }
    assert_eq!(c.runs(), 2);
    assert!(solver.history().unwrap().is_empty());
    profile["physics"][1]["unit"] = json!("K");
    c.set(&profile);
    assert!(BatchSolver::open(&c.profile, &c.dir, flag()).is_err());
}
#[test]
fn cache_invalidates_for_model_profile_and_accuracy() {
    let c = Case::new();
    let mut s = c.solver(flag());
    let mut r = s.request(params()).unwrap();
    let result = s.evaluate(&r).unwrap();
    assert_eq!(result.outputs["T"].value, 499.75);
    let d = Path::new(&result.metadata["run_dir"]);
    for f in [
        "request.json",
        "launch.json",
        "result.json",
        "stdout.log",
        "stderr.log",
    ] {
        assert!(d.join(f).is_file());
    }
    assert_eq!(s.evaluate(&r).unwrap().metadata["cache"], "hit");
    assert_eq!(c.runs(), 1);
    r.requested_accuracy = Some(0.001);
    s.evaluate(&r).unwrap();
    r.study = json!({"mesh":2});
    s.evaluate(&r).unwrap();
    assert_eq!(c.runs(), 3);
    fs::write(
        c.dir.join("heater.json"),
        r#"{"offset":21,"linear":12,"quadratic":-0.04}"#,
    )
    .unwrap();
    assert!(s.evaluate(&r).is_err());
    let mut changed = c.solver(flag());
    let other = changed.request(params()).unwrap();
    assert_ne!(r.model_hash, other.model_hash);
    assert_eq!(changed.evaluate(&other).unwrap().outputs["T"].value, 500.75);
    let mut config = c.config();
    config["solver_revision"] = json!("2");
    c.set(&config);
    assert_ne!(changed.identity(), c.solver(flag()).identity());
}
#[test]
fn model_dependencies_are_staged_and_invalidate_cache() {
    let c = Case::new();
    let mut config = c.config();
    config["resources"] = json!({"geometry.txt": "mesh.dat"});
    fs::write(c.dir.join("mesh.dat"), "mesh A").unwrap();
    c.set(&config);
    let mut s = c.solver(flag());
    let request = s.request(params()).unwrap();
    let result = s.evaluate(&request).unwrap();
    let copy = Path::new(&result.metadata["run_dir"]).join("geometry.txt");
    assert_eq!(fs::read_to_string(copy).unwrap(), "mesh A");
    fs::write(c.dir.join("mesh.dat"), "mesh B").unwrap();
    assert!(s.evaluate(&request).is_err());
    assert_ne!(s.identity(), c.solver(flag()).identity());
    config["resources"] = json!({"MODEL.BIN": "mesh.dat"});
    c.set(&config);
    assert!(BatchSolver::open(&c.profile, &c.dir, flag()).is_err());
}
#[test]
fn root_checkpoint_and_queue_resume_are_bound_to_model() {
    let c = Case::new();
    let r = c.success(
        "run",
        &[
            "--state",
            "state.json",
            "--lower",
            "1",
            "--upper",
            "100",
            "--target",
            "500",
        ],
    );
    assert_eq!(r["evaluations"], 8);
    assert!((r["root"].as_f64().unwrap() - 47.530492340404).abs() < 1e-8);
    let count = c.runs();
    let r2 = c.success("resume", &["--state", "state.json"]);
    assert_eq!(r, r2);
    assert_eq!(c.runs(), count);
    fs::write(c.dir.join("jobs.json"), r#"[{"P":1},{"P":100}]"#).unwrap();
    let args = ["--jobs", "jobs.json", "--checkpoint", "queue.json"];
    assert_eq!(c.success("queue", &args)["completed"], 2);
    let n = c.runs();
    c.success("queue", &args);
    assert_eq!(n, c.runs());
    fs::write(c.dir.join("jobs.json"), r#"[{"P":2}]"#).unwrap();
    assert!(!c.cli("queue", &args).status.success());
    let mut config = c.config();
    config["solver_revision"] = json!("new solver");
    c.set(&config);
    assert!(!c.cli("resume", &["--state", "state.json"]).status.success());
}
#[cfg(unix)]
#[test]
fn failure_timeout_and_cancellation_preserve_pending_and_logs() {
    let c = Case::new();
    let failures = [
        ("echo diagnostic >&2; exit 7", "exit status"),
        ("true", "expected output"),
        ("echo invalid > result.json", "invalid result JSON"),
        (
            r#"echo '{"status":"succeeded","convergence":{"converged":false},"outputs":{}}' > result.json"#,
            "did not converge",
        ),
        (
            r#"echo '{"status":"succeeded","convergence":{"converged":true},"outputs":{"T":{"value":30,"unit":"m"}}}' > result.json"#,
            "wrong result unit",
        ),
    ];
    for (script, why) in failures {
        c.script(script);
        let mut s = c.solver(flag());
        let req = s.request(params()).unwrap();
        let err = s.evaluate(&req).unwrap_err().to_string();
        assert!(err.contains(why), "{err}");
        assert!(s.evaluate(&req).is_err());
    }
    assert_eq!(c.runs(), failures.len() * 2);
    c.script("sleep 5");
    let sflag = flag();
    let mut s = c.solver(sflag.clone());
    let mut req = s.request(params()).unwrap();
    req.time_limit_ms = Some(40);
    assert!(s
        .evaluate(&req)
        .unwrap_err()
        .to_string()
        .contains("timeout"));
    req.time_limit_ms = None;
    let runs = c.runs();
    let task = std::thread::spawn(move || s.evaluate(&req));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while c.runs() == runs && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    sflag.store(true, Ordering::Relaxed);
    assert!(task
        .join()
        .unwrap()
        .unwrap_err()
        .to_string()
        .contains("cancelled"));
    let mut cfg = c.config();
    cfg["timeout_ms"] = json!(50);
    c.set(&cfg);
    let args = [
        "--state",
        "failed.json",
        "--lower",
        "1",
        "--upper",
        "100",
        "--target",
        "500",
        "--max-evaluations",
        "2",
    ];
    assert!(!c.cli("run", &args).status.success());
    assert!(!c
        .cli("resume", &["--state", "failed.json"])
        .status
        .success());
    let n = c.runs();
    assert!(!c
        .cli("resume", &["--state", "failed.json"])
        .status
        .success());
    assert_eq!(c.runs(), n);
    let st = ntk_runtime::ManualExperiment::load(c.dir.join("failed.json")).unwrap();
    assert_eq!(st.failed_solver_attempts(), 2);
    assert!(st.results().is_empty());
}
#[cfg(unix)]
#[test]
fn vendor_profiles_pass_arguments_and_parse_configured_table() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../adapters");
    for (family, args) in [
        (
            "comsol",
            vec![
                "-inputfile",
                "model.mph",
                "-outputfile",
                "solved.mph",
                "-study",
                "std1",
                "-pname",
                "P",
                "-plist",
                "47.5[kW]",
            ],
        ),
        (
            "ansys",
            vec!["-b", "-i", "input.dat", "-o", "mapdl.log", "-j", "ntk"],
        ),
    ] {
        let c = Case::new();
        c.script("printf 'status,converged,temperature_degC\\nsucceeded,true,499.75\\n' > temperature.csv");
        let mut cfg: Value =
            serde_json::from_slice(&fs::read(examples.join(family).join("profile.json")).unwrap())
                .unwrap();
        cfg["executable"] = c.config()["executable"].clone();
        cfg["model"] = json!("original.dat");
        let initial = "P={{param:P}}";
        fs::write(c.dir.join("original.dat"), initial).unwrap();
        c.set(&cfg);
        let mut s = c.solver(flag());
        let r = s.request(params()).unwrap();
        let value = s.evaluate(&r).unwrap();
        assert_eq!(value.outputs["T"].value, 499.75);
        let dir = Path::new(&value.metadata["run_dir"]);
        let launch: Value =
            serde_json::from_slice(&fs::read(dir.join("launch.json")).unwrap()).unwrap();
        assert_eq!(launch["arguments"], json!(args));
        if family == "ansys" {
            assert_eq!(fs::read_to_string(dir.join("input.dat")).unwrap(), "P=47.5");
        }
        assert_eq!(
            fs::read_to_string(c.dir.join("original.dat")).unwrap(),
            initial
        );
        c.script("printf 'status,converged,temperature_degC\\nsucceeded,false,499.75\\n' > temperature.csv");
        let mut s = c.solver(flag());
        let r = s.request(params()).unwrap();
        assert!(s.evaluate(&r).is_err());
    }
}

#[cfg(unix)]
#[test]
fn parallel_study_overlaps_processes_but_returns_input_order() {
    let c = Case::new();
    // Neither child can finish until the other has started. A sequential
    // implementation times out on the first input.
    c.script(r#"
touch "../../ready-$1"
for attempt in $(seq 1 200); do
  [ -f ../../ready-1 ] && [ -f ../../ready-3 ] && break
  sleep 0.02
done
test -f ../../ready-1 && test -f ../../ready-3
printf '{"status":"succeeded","convergence":{"converged":true},"outputs":{"T":{"unit":"degC","value":%s}}}' "$1" > result.json"#);
    let mut profile = c.config();
    profile["args"] = json!(["{{param:P}}"]);
    profile["cache"] = json!(false);
    c.set(&profile);
    fs::write(
        c.dir.join("study.json"),
        r#"{"kind":"uniform","bounds":[1,4],"points":4,"quantity":"T","workers":2}"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ntk-cli"))
        .current_dir(&c.dir)
        .args([
            "study",
            "--job",
            "study.json",
            "--profile",
            "connection.json",
            "--output",
            "report.json",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let r: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        r,
        serde_json::from_slice::<Value>(&fs::read(c.dir.join("report.json")).unwrap()).unwrap()
    );
    assert_eq!(
        r["report"]["samples"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["value"].as_f64().unwrap())
            .collect::<Vec<_>>(),
        [1., 2., 3., 4.]
    );
    assert_eq!(c.runs(), 4);
}

#[cfg(unix)]
#[test]
fn scientific_table_preserves_precision_and_rejects_unsuccessful_rows() {
    let c = Case::new();
    for (row, accepted) in [
        ("1.0 1.0 0.02499996125461920", true),
        ("1.0 0.0 0.025", false),
        ("0.0 1.0 0.025", false),
        ("1.0 0.025", false),
    ] {
        c.script(&format!(
            "printf 'status converged temperature\\n {row}\\n' > result.json"
        ));
        let mut p = c.config();
        p["output_format"] = json!({"kind":"numeric_table","status_column":"status","convergence_column":"converged","columns":{"T":"temperature"}});
        c.set(&p);
        let mut s = c.solver(flag());
        let r = s.evaluate(&s.request(params()).unwrap());
        assert_eq!(r.is_ok(), accepted);
        if accepted {
            let v = r.unwrap();
            assert_eq!(v.outputs["T"].value, 0.024_999_961_254_619_2);
            assert_eq!(v.metadata["adapter_version"], "0.4.0");
        }
    }
}

#[test]
fn advanced_design_rejects_mismatched_fidelities_and_insufficient_budget_before_launch() {
    let c = Case::new();
    let mut lower = c.config();
    lower["inputs"] = json!({"P":"W"});
    fs::write(c.dir.join("low.json"), serde_json::to_vec(&lower).unwrap()).unwrap();
    let study = |job: Value| {
        fs::write(c.dir.join("study.json"), serde_json::to_vec(&job).unwrap()).unwrap();
        Command::new(env!("CARGO_BIN_EXE_ntk-cli"))
            .current_dir(&c.dir)
            .args([
                "study",
                "--job",
                "study.json",
                "--profile",
                "connection.json",
            ])
            .output()
            .unwrap()
    };
    let out = study(
        json!({"kind":"multi_fidelity_optimize","bounds":{"P":[1,100]},"quantity":"T","low_profile":"low.json","rho":1,"options":{"initial":2,"evaluations":3,"candidates":4,"length_scale":0.3}}),
    );
    assert!(
        !out.status.success() && String::from_utf8_lossy(&out.stderr).contains("matching inputs")
    );
    assert_eq!(c.runs(), 0);
    let out = study(
        json!({"kind":"sobol_indices","bounds":{"P":[1,100]},"quantity":"T","base_points":16,"max_evaluations":47}),
    );
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("budget"));
    assert_eq!(c.runs(), 0);
}

#[cfg(unix)]
#[test]
fn comsol_method_rebuilds_one_tuple_and_keeps_failed_evidence() {
    let c = Case::new();
    let profile: Value = serde_json::from_slice(
        &fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../adapters/comsol/method-profile.json"),
        )
        .unwrap(),
    )
    .unwrap();
    c.script("printf 'status,converged,T\\nsucceeded,true,45\\n' > temperature.csv");
    let mut profile = profile;
    profile["executable"] = c.config()["executable"].clone();
    profile["model"] = json!("heater.json");
    c.set(&profile);
    let mut solver = c.solver(flag());
    let req = solver
        .request(BTreeMap::from([
            ("voltage".into(), 35.0),
            ("width".into(), 0.8),
        ]))
        .unwrap();
    let v = solver.evaluate(&req).unwrap();
    let dir = Path::new(&v.metadata["run_dir"]);
    let launch: Value =
        serde_json::from_slice(&fs::read(dir.join("launch.json")).unwrap()).unwrap();
    assert_eq!(
        launch["arguments"],
        json!([
            "-inputfile",
            "model.mph",
            "-outputfile",
            "solved.mph",
            "-methodcall",
            "ntkEvaluate",
            "-pname",
            "voltage,width",
            "-plist",
            "35[mV],0.8[mm]",
            "-nosave"
        ])
    );
    assert!(!dir.join("model.mph").exists());
    assert!(c.dir.join("heater.json").exists());
    assert_eq!(solver.evaluate(&req).unwrap().metadata["cache"], "hit");
    c.script("printf 'status,converged,T\\nsucceeded,false,45\\n' > temperature.csv");
    let mut solver = c.solver(flag());
    let req = solver
        .request(BTreeMap::from([
            ("voltage".into(), 35.0),
            ("width".into(), 0.8),
        ]))
        .unwrap();
    assert!(solver.evaluate(&req).is_err());
    assert!(fs::read_dir(c.dir.join("runs")).unwrap().any(|d| d
        .unwrap()
        .path()
        .join("model.mph")
        .is_file()));
}
#[cfg(unix)]
#[test]
fn quantitative_evidence_required_before_caching() {
    let c = Case::new();
    for (residual, accepted) in [("null", false), ("0.3", false), ("0.0001", true)] {
        c.script(&format!("printf '%s' '{{\"status\":\"succeeded\",\"convergence\":{{\"converged\":true,\"residual\":{residual}}},\"outputs\":{{\"T\":{{\"value\":12,\"unit\":\"degC\"}}}}}}' > result.json"));
        let mut profile = c.config();
        profile["residual_limit"] = json!(0.001);
        c.set(&profile);
        let mut solver = c.solver(flag());
        let r = solver.request(params()).unwrap();
        assert_eq!(solver.evaluate(&r).is_ok(), accepted);
    }
}
