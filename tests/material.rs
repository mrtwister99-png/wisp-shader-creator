use wisp_shader_creator::material::{
    compile_rule, cooling_spark_rule, default_materials, unique_material_name,
    validate_material_name, MaterialRegistry, MAX_MATERIAL_NAME_CHARS, NEW_MATERIAL_SOURCE,
};

#[test]
fn compiles_default_cyan_pink_and_pulse_rules() {
    for rule in default_materials() {
        let compiled = compile_rule(&rule.source)
            .unwrap_or_else(|diagnostics| panic!("{} failed: {diagnostics:?}", rule.name));
        assert!(compiled.wgsl_source.contains("fn evaluate_material"));
    }
}

#[test]
fn accepts_vec3_let_arithmetic_and_allowlisted_functions() {
    let rule = r#"let phase = fract(stroke_u - time * 0.4);
let band = 1.0 - smoothstep(0.02, 0.12, abs(phase - 0.5));
color = mix(vec3(0.0, 0.1, 0.2), vec3(1.0, 0.2, 0.7), band);
emission = 0.35 + 2.5 * band;"#;

    let compiled = compile_rule(rule).unwrap();
    assert!(compiled.wgsl_source.contains("let phase = fract("));
    assert!(compiled.wgsl_source.contains("mix(vec3<f32>"));
}

#[test]
fn rejects_unknown_symbols_and_type_mismatches() {
    for rule in [
        "color = vec3(missing, 0.0, 0.0); emission = 1.0;",
        "color = 1.0; emission = 1.0;",
        "color = vec3(1.0, 0.0, 0.0); emission = vec3(1.0, 1.0, 1.0);",
    ] {
        assert!(compile_rule(rule).is_err(), "accepted invalid rule: {rule}");
    }
}

#[test]
fn rejects_disallowed_functions() {
    let rule = "color = vec3(sin(time), 0.0, 0.0); emission = 1.0;";

    assert!(compile_rule(rule).is_err());
}

#[test]
fn invalid_rule_keeps_last_valid_material() {
    let source = default_materials()
        .into_iter()
        .find(|rule| rule.name == "cyan")
        .unwrap()
        .source;
    let mut registry = MaterialRegistry::default();
    registry.update("cyan", &source).unwrap();
    let last_valid = registry.get("cyan").unwrap().clone();

    assert!(registry
        .update("cyan", "color = vec3(unknown, 0.0, 0.0); emission = 1.0;")
        .is_err());
    assert_eq!(registry.get("cyan"), Some(&last_valid));
}

#[test]
fn reversing_the_pulse_time_sign_reverses_the_compiled_phase_expression() {
    let pulse = default_materials()
        .into_iter()
        .find(|rule| rule.name == "pulse")
        .unwrap();
    let reversed_source = pulse.source.replace("time * 0.4", "time * -0.4");
    let forward = compile_rule(&pulse.source).unwrap();
    let reversed = compile_rule(&reversed_source).unwrap();

    assert!(forward.wgsl_source.contains("stroke_u - (time * 0.4)"));
    assert!(reversed.wgsl_source.contains("stroke_u - (time * (-0.4))"));
}

#[test]
fn a_material_name_is_one_plain_dsl_token() {
    for good in ["cyan", "chladnouci_jiskra", "_x", "a1"] {
        assert!(
            validate_material_name(good).is_ok(),
            "{good} must be usable in the DSL"
        );
    }
    for bad in [
        "",
        " cyan",
        "cyan ",
        "1cyan",
        "chladnoucí",
        "two words",
        "a-b",
    ] {
        assert!(
            validate_material_name(bad).is_err(),
            "{bad:?} must be refused"
        );
    }
    assert!(validate_material_name(&"a".repeat(MAX_MATERIAL_NAME_CHARS + 1)).is_err());
}

#[test]
fn a_new_material_name_never_collides_with_an_existing_one() {
    let existing = ["cyan", "pink", "cyan_2"];

    assert_eq!(unique_material_name(existing, "pulse"), "pulse");
    assert_eq!(unique_material_name(existing, "cyan"), "cyan_3");
    assert_eq!(unique_material_name(existing, "pink"), "pink_2");
}

#[test]
fn a_new_material_starts_from_a_rule_that_compiles() {
    let compiled = compile_rule(NEW_MATERIAL_SOURCE).expect("the starter rule is valid");

    assert!(compiled.wgsl_source.contains("evaluate_material"));
}

#[test]
fn the_cooling_spark_turns_from_age_not_from_the_scene_clock() {
    let rule = cooling_spark_rule();
    assert_eq!(rule.name, "chladnouci_jiskra");
    assert!(
        !rule.source.contains("time"),
        "the transition must not depend on the global clock: {}",
        rule.source
    );

    let compiled = compile_rule(&rule.source).expect("the example rule compiles");
    // Fresh geometry (age 0) keeps the first colour of the mix and full
    // emission; everything older cools towards the blue end.
    assert!(compiled.wgsl_source.contains("smoothstep(0.0, 1.4, age)"));
    assert!(compiled
        .wgsl_source
        .contains("mix(vec3<f32>(1.0, 0.93, 0.72)"));
    assert!(compiled.wgsl_source.contains("vec3<f32>(0.05, 0.25, 0.9)"));
    assert!(compiled.wgsl_source.contains("emission = ("));
}

#[test]
fn a_moved_flight_redraws_the_tip_at_age_zero() {
    use wisp_shader_creator::program::Project;
    use wisp_shader_creator::timeline::compile_source;

    // The renderer feeds `age = scene_time - vertex birth`, so a tip drawn at
    // the flight's new start is fresh again, whatever the scene time is.
    let project = Project {
        source: r#"FLIGHT jiskra AT 1.4 LAYER let {
POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0
BEGIN_STROKE spark MATERIAL chladnouci_jiskra
FORWARD 0.4 OVER 0.4
END_STROKE
}
"#
        .to_string(),
        ..Project::empty()
    };
    let timeline = compile_source(&project.source).expect("the flight compiles");
    let flight = &timeline.flights()[0];
    let stroke = timeline
        .strokes()
        .iter()
        .find(|stroke| stroke.name == "spark")
        .expect("the spark exists");

    assert!((flight.start - 1.4).abs() < 1e-6);
    assert!((stroke.vertices[0].birth - 1.4).abs() < 1e-6);
    assert!(
        (flight.start - stroke.vertices[0].birth).abs() < 1e-6,
        "the tip's age is zero at the moved start"
    );
}
