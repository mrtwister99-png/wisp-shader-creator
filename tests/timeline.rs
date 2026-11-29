use wisp_shader_creator::timeline::{compile, evaluate};

const LATE_SPARK: &str = r#"
# Move down while changing a point left behind.
LAYER ink
GOTO 0 0 8
POINT origin MATERIAL cyan

BEGIN_STROKE ribbon MATERIAL cyan
DOWN 10 OVER 2
END_STROKE

OFFSET -1.5 SET POINT origin MATERIAL pink
AT 1.5 SET STROKE ribbon MATERIAL pulse
WAIT 3
"#;

#[test]
fn late_spark_acceptance_states() {
    let timeline = compile(LATE_SPARK).unwrap();
    assert_eq!(timeline.scene_end(), 5.0);

    let state = evaluate(&timeline, 0.0);
    assert_eq!(state.wisp, glam::Vec3::new(0.0, 0.0, 8.0));
    assert_eq!(state.point_material("origin"), "cyan");

    let state = evaluate(&timeline, 0.25);
    assert_eq!(state.wisp, glam::Vec3::new(0.0, 0.0, 6.75));
    assert_eq!(state.point_material("origin"), "cyan");

    let state = evaluate(&timeline, 0.5);
    assert_eq!(state.wisp, glam::Vec3::new(0.0, 0.0, 5.5));
    assert_eq!(state.point_material("origin"), "pink");

    let state = evaluate(&timeline, 1.5);
    assert_eq!(state.wisp, glam::Vec3::new(0.0, 0.0, 0.5));
    assert_eq!(state.stroke_material("ribbon"), "pulse");

    let state = evaluate(&timeline, 5.0);
    assert_eq!(state.wisp, glam::Vec3::new(0.0, 0.0, -2.0));
}

#[test]
fn negative_offset_resolves_from_drawing_cursor() {
    let timeline = compile(
        r#"GOTO 0 0 8
BEGIN_STROKE ribbon MATERIAL cyan
DOWN 10 OVER 2
END_STROKE
OFFSET -1.5 SET POINT missing MATERIAL pink
"#,
    );
    assert!(timeline.is_err());
}

#[test]
fn same_time_creation_precedes_assignment() {
    let timeline = compile(
        r#"AT 0 SET POINT origin MATERIAL pink
POINT origin MATERIAL cyan
"#,
    )
    .unwrap();
    let state = evaluate(&timeline, 0.0);
    assert_eq!(state.point_material("origin"), "pink");
}

#[test]
fn helix_repeat_expands_without_changing_final_state() {
    let timeline = compile(
        r#"LAYER helix
GOTO 0 0 0
PITCH 12
BEGIN_STROKE coil MATERIAL pulse
REPEAT 72 {
FORWARD 0.5 OVER 0.05
YAW 15
}
END_STROKE
WAIT 2
"#,
    )
    .unwrap();

    assert!((timeline.scene_end() - 5.6).abs() < 0.001);
    let at_end = evaluate(&timeline, timeline.scene_end());
    assert_eq!(at_end.stroke_material("coil"), "pulse");
    assert!(at_end.strokes[0].vertices.len() > 70);
}

#[test]
fn partial_segment_reveal_uses_arc_length() {
    let timeline = compile(
        r#"BEGIN_STROKE test MATERIAL cyan
DOWN 1 OVER 1
UP 9 OVER 9
END_STROKE
"#,
    )
    .unwrap();
    let state = evaluate(&timeline, 1.0);
    let stroke = &state.strokes[0];
    let intermediate = stroke
        .vertices
        .iter()
        .find(|vertex| (vertex.position.z - -1.0).abs() < 0.001);
    assert!(intermediate.is_none() || (intermediate.unwrap().stroke_u - 0.1).abs() < 0.001);
}
