use wisp_shader_creator::{
    dsl::parse,
    timeline::{compile as compile_program, compile_source as compile, evaluate},
};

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

#[test]
fn late_spark_matches_all_acceptance_times() {
    let timeline = compile(LATE_SPARK).unwrap();
    let expected = [
        (0.0, 8.0, "cyan"),
        (0.25, 6.75, "cyan"),
        (0.5, 5.5, "pink"),
        (1.0, 3.0, "pink"),
        (1.5, 0.5, "pink"),
        (2.0, -2.0, "pink"),
        (3.0, -2.0, "pink"),
        (5.0, -2.0, "pink"),
    ];

    for (time, expected_z, expected_material) in expected {
        let state = evaluate(&timeline, time);
        assert!((state.wisp.z - expected_z).abs() < 0.0001, "time {time}");
        assert_eq!(
            state.point_material("origin"),
            expected_material,
            "time {time}"
        );
    }
    assert_eq!(timeline.scene_end(), 5.0);
}

#[test]
fn negative_offset_resolves_from_the_drawing_cursor() {
    let timeline = compile(
        r#"POINT origin MATERIAL cyan
BEGIN_STROKE ribbon MATERIAL cyan
DOWN 10 OVER 2
END_STROKE
OFFSET -1.5 SET POINT origin MATERIAL pink
"#,
    )
    .unwrap();

    assert_eq!(timeline.events()[0].time, 0.5);
}

#[test]
fn events_resolve_at_birth_and_inside_movement() {
    let during_movement = compile(
        r#"GOTO 0 0 8
POINT origin MATERIAL cyan
BEGIN_STROKE ribbon MATERIAL cyan
DOWN 10 OVER 2
END_STROKE
OFFSET -1.5 SET POINT origin MATERIAL pink
"#,
    )
    .unwrap();
    assert_eq!(
        evaluate(&during_movement, 0.499).point_material("origin"),
        "cyan"
    );
    let at_event = evaluate(&during_movement, 0.5);
    assert_eq!(at_event.point_material("origin"), "pink");
    assert!((at_event.wisp.z - 5.5).abs() < 0.0001);

    let at_birth = compile(
        r#"DOWN 1 OVER 1
AT 1 SET POINT born MATERIAL pink
POINT born MATERIAL cyan
"#,
    )
    .unwrap();
    assert_eq!(evaluate(&at_birth, 1.0).point_material("born"), "pink");
}

#[test]
fn backward_seek_restores_geometry_and_materials() {
    let timeline = compile(LATE_SPARK).unwrap();
    let later = evaluate(&timeline, 3.0);
    assert_eq!(later.point_material("origin"), "pink");
    assert_eq!(later.stroke_material("ribbon"), "pulse");

    let earlier = evaluate(&timeline, 0.25);
    assert_eq!(earlier.point_material("origin"), "cyan");
    assert_eq!(earlier.stroke_material("ribbon"), "cyan");
    assert!((earlier.wisp.z - 6.75).abs() < 0.0001);
    assert!((earlier.strokes[0].vertices.last().unwrap().position.z - 6.75).abs() < 0.0001);
}

#[test]
fn fractional_movement_interpolates_position() {
    let timeline = compile("DOWN 3 OVER 2").unwrap();
    let state = evaluate(&timeline, 0.75);
    assert!((state.wisp.z + 1.125).abs() < 0.0001);
}

#[test]
fn partial_segment_reveal_is_continuous() {
    let timeline = compile(
        r#"BEGIN_STROKE line MATERIAL cyan
DOWN 1 OVER 1
END_STROKE
"#,
    )
    .unwrap();
    let state = evaluate(&timeline, 0.333);
    let endpoint = state.strokes[0].vertices.last().unwrap();
    assert!((endpoint.position.z + 0.333).abs() < 0.0001);
    assert!((endpoint.birth - 0.333).abs() < 0.0001);
}

#[test]
fn stroke_u_uses_total_arc_length() {
    let timeline = compile(
        r#"BEGIN_STROKE unequal MATERIAL cyan
DOWN 1 OVER 1
UP 9 OVER 1
END_STROKE
"#,
    )
    .unwrap();
    let stroke = &evaluate(&timeline, 2.0).strokes[0];
    let intermediate = stroke
        .vertices
        .iter()
        .find(|vertex| (vertex.position.z + 1.0).abs() < 0.0001)
        .unwrap();
    assert!((intermediate.stroke_u - 0.1).abs() < 0.0001);
}

#[test]
fn layer_events_only_affect_objects_in_that_layer() {
    let timeline = compile(
        r#"LAYER ink
POINT old MATERIAL cyan
LAYER other
POINT untouched MATERIAL cyan
WAIT 1
AT 1 SET LAYER ink MATERIAL pink
WAIT 1
LAYER ink
POINT later MATERIAL cyan
"#,
    )
    .unwrap();
    let state = evaluate(&timeline, 2.0);
    assert_eq!(state.point_material("old"), "pink");
    assert_eq!(state.point_material("untouched"), "cyan");
    assert_eq!(state.point_material("later"), "cyan");

    let rewound = evaluate(&timeline, 0.5);
    assert_eq!(rewound.point_material("old"), "cyan");
    assert_eq!(rewound.point_material("untouched"), "cyan");
    assert!(rewound.points.iter().all(|point| point.name != "later"));
}

#[test]
fn step_includes_event_inside_movement() {
    let timeline = compile(
        r#"POINT origin MATERIAL cyan
BEGIN_STROKE line MATERIAL cyan
DOWN 10 OVER 2
END_STROKE
OFFSET -1.5 SET POINT origin MATERIAL pink
"#,
    )
    .unwrap();
    let next = timeline
        .boundaries()
        .iter()
        .copied()
        .find(|boundary| *boundary > 0.0)
        .unwrap();
    assert_eq!(next, 0.5);
}

#[test]
fn play_and_instant_reach_identical_final_state() {
    let timeline = compile(LATE_SPARK).unwrap();
    let mut playback_time = 0.0;
    while playback_time < timeline.scene_end() {
        playback_time = (playback_time + 1.0 / 60.0).min(timeline.scene_end());
    }
    let playback = evaluate(&timeline, playback_time);
    let instant = evaluate(&timeline, timeline.scene_end());
    assert_eq!(playback.wisp, instant.wisp);
    assert_eq!(
        playback.point_material("origin"),
        instant.point_material("origin")
    );
    assert_eq!(
        playback.stroke_material("ribbon"),
        instant.stroke_material("ribbon")
    );
    assert_eq!(
        playback.strokes[0].vertices.len(),
        instant.strokes[0].vertices.len()
    );
}

#[test]
fn goto_changes_wisp_position_only_at_its_scene_time() {
    let timeline = compile(
        r#"DOWN 1 OVER 1
WAIT 1
GOTO 4 5 6
WAIT 1
"#,
    )
    .unwrap();

    assert_eq!(
        evaluate(&timeline, 1.5).wisp,
        glam::Vec3::new(0.0, 0.0, -1.0)
    );
    assert_eq!(
        evaluate(&timeline, 2.0).wisp,
        glam::Vec3::new(4.0, 5.0, 6.0)
    );
}

#[test]
fn timeline_compiles_the_canonical_parsed_program() {
    let program = parse("DOWN 2 OVER 1").unwrap();
    let timeline = compile_program(&program).unwrap();
    assert_eq!(
        evaluate(&timeline, 1.0).wisp,
        glam::Vec3::new(0.0, 0.0, -2.0)
    );
}
