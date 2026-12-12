use super::*;
fn example() -> Value {
    serde_json::from_str(include_str!("../../../../examples/studies/workflow.json")).unwrap()
}
fn run(job: Value) -> Result<(Value, bool)> {
    super::super::execute(job, Path::new("."), None, Arc::new(AtomicBool::new(false)))
}
#[test]
fn predicted_and_measured_fronts_are_distinct() {
    let (a, ok) = run(example()).unwrap();
    assert!(ok);
    let r = &a["report"];
    assert_eq!(r["evaluations"], 16);
    assert_eq!(r["optimization"]["evaluations"], 48);
    assert_eq!(r["observations"].as_array().unwrap().len(), 10);
    assert_eq!(r["confirmed_front"].as_array().unwrap().len(), 2);
    for row in r["confirmed_front"].as_array().unwrap() {
        let x = row["point"]["x"].as_f64().unwrap();
        assert!((0.25..=1.75).contains(&x));
        assert_eq!(row["outputs"]["f1"], x * x);
    }
    let mut job = example();
    job["budget"]["max_workers"] = json!(1);
    let b = run(job).unwrap().0;
    for key in [
        "adaptive",
        "models",
        "predicted_front",
        "uncertainty",
        "confirmation",
    ] {
        assert_eq!(r[key], b["report"][key]);
    }
}
#[test]
fn rejects_bad_preflight_and_interrupts_before_execution() {
    for (key, value) in [
        ("/budget/max_evaluations", json!(15)),
        ("/problem/parameters/x/unit", json!("m")),
        ("/stages/surrogate", json!(false)),
    ] {
        let mut job = example();
        *job.pointer_mut(key).unwrap() = value;
        assert!(run(job).is_err());
    }
    let mut job = example();
    job["strategy"] = json!({"optimizer":"brent"});
    assert!(run(job).is_err());
    let mut duplicate = example();
    duplicate["points"] = json!([{"x":0.0}]);
    duplicate["budget"]["max_evaluations"] = json!(17);
    assert!(run(duplicate)
        .unwrap_err()
        .to_string()
        .contains("duplicate"));
    assert!(super::super::execute(
        example(),
        Path::new("."),
        None,
        Arc::new(AtomicBool::new(true))
    )
    .is_err());
}
#[test]
fn acceptance_can_fail_after_a_valid_run() {
    let mut job = example();
    job["stages"]["validation"]["max_cv_rmse"] = json!(0.);
    let (value, ok) = run(job).unwrap();
    assert!(!ok);
    assert_eq!(value["report"]["accepted"], false);
    assert_eq!(value["report"]["evaluations"], 16);
}
#[test]
fn supplied_data_fit_without_a_single_evaluation() {
    let mut job = example();
    job["stages"] = json!({"surrogate":true,"uncertainty":10});
    job["budget"]["max_evaluations"] = json!(0);
    job["observations"] = json!([0., 0.5, 1., 1.5, 2.]
        .map(|x| json!({"point":{"x":x},"outputs":super::super::pareto::schaffer(x)})));
    let (a, ok) = run(job).unwrap();
    assert!(ok);
    assert_eq!(a["report"]["evaluations"], 0);
    assert!(a["report"]["uncertainty"]["f1"]["mean"].is_number());
}
#[test]
fn direct_search_and_explicit_override() {
    let mut job = json!({"kind":"workflow","problem":{"evaluator":"sphere","parameters":{"x":{"unit":"1","bounds":[-3,1]}},
        "observables":{"y":"1"},"objectives":[{"output":"y","goal":"minimize"}]},
        "stages":{"optimization":50},"budget":{"max_evaluations":50},"seed":1});
    let (a, ok) = run(job.clone()).unwrap();
    assert!(ok);
    assert_eq!(a["report"]["strategy"]["optimizer"], "brent");
    assert!(
        a["report"]["measured_front"][0]["outputs"]["y"]
            .as_f64()
            .unwrap()
            < 1e-12
    );
    job["problem"]["parameters"]["y"] = json!({"unit":"1","bounds":[-1,3]});
    job["strategy"] = json!({"derivatives":true});
    let (a, ok) = run(job.clone()).unwrap();
    assert!(ok);
    assert_eq!(a["report"]["strategy"]["optimizer"], "lbfgsb");
    assert!(
        a["report"]["measured_front"][0]["outputs"]["y"]
            .as_f64()
            .unwrap()
            < 1e-9
    );
    job["strategy"] = json!({"optimizer":"screening"});
    let (a, ok) = run(job).unwrap();
    assert!(ok);
    assert_eq!(a["report"]["strategy"]["reasons"]["optimizer"], "manual");
    assert_eq!(a["report"]["evaluations"], 50);
}
