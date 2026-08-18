use true_strike::scheme::{ConfigLoadPhase, ParameterValue, decode};

#[test]
fn documented_fixture_materializes_with_numeric_categories_and_order() {
    let config = decode(include_bytes!("fixtures/config/documented_v1.json")).unwrap();
    let ParameterValue::Object(fields) = &config.stages[0].parameters else {
        panic!("object")
    };
    assert_eq!(fields[0].0, "null_kept");
    assert!(matches!(fields[0].1, ParameterValue::Null));
    assert!(matches!(fields[1].1, ParameterValue::Int64(-2)));
    assert!(matches!(fields[2].1, ParameterValue::Float64(_)));
}

#[test]
fn all_object_levels_reject_duplicates() {
    let parameter_duplicate = br#"{"format_version":1,"scheme_id":"a","revision":1,"name":"a","stages":[{"stage_id":"a","operator_id":"a","enabled":true,"parameters":{"x":1,"x":2}}],"decision_rule":{"kind":"always_pass"}}"#;
    assert!(decode(parameter_duplicate).is_err());

    let expression_duplicate = br#"{"format_version":1,"scheme_id":"a","revision":1,"name":"a","stages":[],"decision_rule":{"kind":"expression","expression":{"kind":"not","operand":{"kind":"literal","kind":"literal","type":"bool","value":true}}}}"#;
    assert!(decode(expression_duplicate).is_err());
}

#[test]
fn failures_expose_decode_phase_without_paths_or_io() {
    let error = decode(&[0xff]).unwrap_err();
    assert_eq!(error.phase(), ConfigLoadPhase::Decode);
    assert!(!error.diagnostic().is_empty());
}
