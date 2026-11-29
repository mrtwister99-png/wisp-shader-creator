use wisp_shader_creator::material::{compile_rule, default_materials, MaterialRegistry};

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
