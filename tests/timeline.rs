use wisp_shader_creator::{
    dsl::parse,
    program::Project,
    timeline::{compile as compile_program, compile_source as compile, evaluate},
};

/// The real built-in project source; the tests must not duplicate it.
fn late_spark_source() -> String {
    Project::late_spark().source
}

fn neon_helix_source() -> String {
    Project::neon_helix().source
}

#[test]
fn the_built_in_late_spark_source_compiles_as_shipped() {
    let source = Project::late_spark().source;
    assert!(
        source.contains("OFFSET -1.5"),
        "the shipped sample keeps the space that separates the command from the number"
    );
    assert!(!source.contains("OFFSET-1.5"));

    let timeline =
        compile(&source).expect("the shipped sample must compile through compile_source");
    assert_eq!(timeline.scene_end(), 5.0);
}

/// The acceptance program: a growing spiral and a spark that flies during it.
const SPIRAL_AND_SPARK: &str = r#"LAYER spirala
BEGIN_STROKE coil MATERIAL pulse
REPEAT 24 {
  FORWARD 0.25 OVER 0.1
  YAW 15
  PITCH 2
}
END_STROKE

FLIGHT jiskra AT 0.8 LAYER jiskry {
  POSE 0 0 1 HEADING 0 1 0 RIGHT 1 0 0
  BEGIN_STROKE spark MATERIAL cyan
  FORWARD 1 OVER 1
  END_STROKE
}
"#;

#[test]
fn a_flight_runs_on_the_shared_clock_without_moving_the_main_program() {
    let timeline = compile(SPIRAL_AND_SPARK).unwrap();
    let without_flight = compile(
        r#"LAYER spirala
BEGIN_STROKE coil MATERIAL pulse
REPEAT 24 {
  FORWARD 0.25 OVER 0.1
  YAW 15
  PITCH 2
}
END_STROKE
"#,
    )
    .unwrap();

    assert_eq!(timeline.flights().len(), 1);
    let flight = &timeline.flights()[0];
    assert_eq!(flight.name, "jiskra");
    assert_eq!(flight.layer, "jiskry");
    assert!((flight.start - 0.8).abs() < 1e-5);
    assert!((flight.end - 1.8).abs() < 1e-5);
    assert!(
        (timeline.scene_end() - without_flight.scene_end()).abs() < 1e-5,
        "a flight must not extend or shorten the main program"
    );
    assert_eq!(timeline.end_pose(), without_flight.end_pose());
    assert_eq!(timeline.end_pose_time(), without_flight.end_pose_time());

    // The spark does not exist before its start, and the spiral keeps growing
    // at the same time as the flight.
    let before = evaluate(&timeline, 0.5);
    assert!(before.strokes.iter().all(|stroke| stroke.name != "spark"));
    let during = evaluate(&timeline, 1.3);
    let spark = during
        .strokes
        .iter()
        .find(|stroke| stroke.name == "spark")
        .expect("the spark is visible while it flies");
    assert_eq!(spark.layer, "jiskry");
    assert!(
        spark.vertices.len() >= 2 && spark.vertices[1].position.y < 1.0,
        "the spark must be only partly grown at 1.3 s"
    );
    let coil = during
        .strokes
        .iter()
        .find(|stroke| stroke.name == "coil")
        .expect("the spiral is visible too");
    let full_coil = evaluate(&timeline, timeline.scene_end())
        .strokes
        .into_iter()
        .find(|stroke| stroke.name == "coil")
        .unwrap();
    assert!(
        coil.vertices.len() < full_coil.vertices.len(),
        "the future of the spiral must not be shown early"
    );

    let pose = timeline.flight_pose_at("jiskra", 1.3).unwrap();
    assert!((pose.position.y - 0.5).abs() < 1e-4);
    assert!((pose.position.z - 1.0).abs() < 1e-4);
    assert_eq!(
        timeline.pose_at(1.3).position,
        without_flight.pose_at(1.3).position,
        "the flight must not move the main Wisp"
    );
    assert_eq!(
        evaluate(&timeline, 1.3).wisp,
        timeline.pose_at(1.3).position
    );
}

#[test]
fn two_flights_keep_their_own_cursor_and_repeat_stays_relative() {
    let timeline = compile(
        r#"FLIGHT first AT 0 LAYER jiskry {
  POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0
  REPEAT 2 {
    FORWARD 1 OVER 1
  }
  OFFSET -0.5 SET LAYER jiskry MATERIAL pink
}

FLIGHT second AT 3 LAYER jiskry {
  POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0
  FORWARD 2 OVER 1
}
"#,
    )
    .unwrap();

    assert_eq!(timeline.flights().len(), 2);
    assert!((timeline.flights()[0].end - 2.0).abs() < 1e-5);
    assert!((timeline.flights()[1].start - 3.0).abs() < 1e-5);
    assert!((timeline.flights()[1].end - 4.0).abs() < 1e-5);
    assert!((timeline.scene_end() - 4.0).abs() < 1e-5);
    assert!((timeline.events()[0].time - 1.5).abs() < 1e-5);
    assert!(
        (timeline.flight_pose_at("first", 2.0).unwrap().position.y - 2.0).abs() < 1e-4,
        "REPEAT inside a flight continues from the flight's own cursor"
    );
    assert!(
        (timeline.flight_pose_at("second", 4.0).unwrap().position.y - 2.0).abs() < 1e-4,
        "the second flight starts at its own pose, not where the first ended"
    );
    assert!(
        (timeline.flight_pose_at("first", 4.0).unwrap().position.y - 2.0).abs() < 1e-4,
        "a later flight must not move the earlier one"
    );
}

#[test]
fn flight_poses_support_starting_upside_down() {
    let timeline = compile(
        r#"FLIGHT loop AT 0 LAYER l {
  POSE 0 0 0 HEADING 0 0 -1 RIGHT 1 0 0
  FORWARD 1 OVER 1
}
"#,
    )
    .unwrap();

    let pose = timeline.flight_pose_at("loop", 1.0).unwrap();
    assert!(pose.heading.z < -0.999);
    assert!(
        (pose.position.z + 1.0).abs() < 1e-4,
        "FORWARD follows the supplied heading, got {}",
        pose.position
    );
}

#[test]
fn invalid_flights_are_reported_with_a_line_and_column() {
    let zero_axis = compile("FLIGHT x AT 0 LAYER l {\n  POSE 0 0 0 HEADING 0 0 0 RIGHT 1 0 0\n}\n")
        .unwrap_err();
    assert!(zero_axis.contains("axes must not be zero"), "{zero_axis}");
    assert!(zero_axis.contains("line 2"), "{zero_axis}");

    let parallel = compile("FLIGHT x AT 0 LAYER l {\n  POSE 0 0 0 HEADING 0 1 0 RIGHT 0 2 0\n}\n")
        .unwrap_err();
    assert!(parallel.contains("must not be parallel"), "{parallel}");

    let nested = compile(
        "FLIGHT x AT 0 LAYER l {\n  POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0\n  FLIGHT y AT 0 LAYER l {\n    POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0\n  }\n}\n",
    )
    .unwrap_err();
    assert!(nested.contains("nested"), "{nested}");

    let inside_repeat = compile(
        "REPEAT 2 {\n  FLIGHT y AT 0 LAYER l {\n    POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0\n  }\n}\n",
    )
    .unwrap_err();
    assert!(inside_repeat.contains("inside REPEAT"), "{inside_repeat}");

    let missing_pose = compile("FLIGHT x AT 0 LAYER l {\n  WAIT 1\n}\n").unwrap_err();
    assert!(
        missing_pose.contains("must start with a POSE"),
        "{missing_pose}"
    );

    let pose_outside = compile("POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0\n").unwrap_err();
    assert!(pose_outside.contains("only allowed"), "{pose_outside}");

    let duplicate = compile(
        "FLIGHT x AT 0 LAYER l {\n  POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0\n}\nFLIGHT x AT 1 LAYER l {\n  POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0\n}\n",
    )
    .unwrap_err();
    assert!(duplicate.contains("duplicate FLIGHT name"), "{duplicate}");

    let negative = compile("FLIGHT x AT -1 LAYER l {\n  POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0\n}\n")
        .unwrap_err();
    assert!(negative.contains("cannot be negative"), "{negative}");
}

#[test]
fn late_spark_acceptance_states() {
    let timeline = compile(&late_spark_source()).unwrap();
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
fn same_time_layer_event_only_affects_objects_created_before_it() {
    let timeline = compile(
        r#"LAYER ink
POINT a MATERIAL cyan
AT 0 SET LAYER ink MATERIAL pink
POINT b MATERIAL cyan
"#,
    )
    .unwrap();
    let state = evaluate(&timeline, 0.0);
    assert_eq!(state.point_material("a"), "pink");
    assert_eq!(state.point_material("b"), "cyan");
}

#[test]
fn event_before_target_creation_at_the_same_time_is_diagnostic() {
    let errors = compile(
        r#"AT 0 SET POINT p MATERIAL pink
POINT p MATERIAL cyan
"#,
    )
    .unwrap_err();
    assert!(
        errors.contains("created at the same time but after the event"),
        "unexpected diagnostic: {errors}"
    );

    let timeline = compile(
        r#"POINT p MATERIAL cyan
AT 0 SET POINT p MATERIAL pink
"#,
    )
    .unwrap();
    assert_eq!(evaluate(&timeline, 0.0).point_material("p"), "pink");
}

#[test]
fn helix_repeat_expands_without_changing_final_state() {
    let timeline = compile(&neon_helix_source()).unwrap();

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
    let timeline = compile(&late_spark_source()).unwrap();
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
POINT born MATERIAL cyan
AT 1 SET POINT born MATERIAL pink
"#,
    )
    .unwrap();
    assert_eq!(evaluate(&at_birth, 1.0).point_material("born"), "pink");
}

#[test]
fn backward_seek_restores_geometry_and_materials() {
    let timeline = compile(&late_spark_source()).unwrap();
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
    let timeline = compile(&late_spark_source()).unwrap();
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

#[test]
fn built_in_projects_compile_from_their_actual_sources() {
    let late_spark = compile(&late_spark_source()).unwrap();
    let neon_helix = compile(&neon_helix_source()).unwrap();

    assert_eq!(late_spark.scene_end(), 5.0);
    assert_eq!(late_spark.events().len(), 2);
    assert_eq!(late_spark.events()[0].time, 0.5);
    assert_eq!(late_spark.events()[1].time, 1.5);
    assert!((neon_helix.scene_end() - 5.6).abs() < 0.001);
}

#[test]
fn empty_project_program_is_valid_and_empty() {
    let project = Project::empty();
    assert_eq!(project.version, 1);
    assert!(project.source.is_empty());
    assert!(project.layer_visibility.is_empty());
    assert_eq!(project.materials.len(), 3);

    let timeline = compile(&project.source).unwrap();
    assert_eq!(timeline.scene_end(), 0.0);
    assert!(timeline.points().is_empty());
    assert!(timeline.strokes().is_empty());
}

#[test]
fn resolved_event_times_are_exposed_per_source_span() {
    let timeline = compile(&late_spark_source()).unwrap();
    let offset_span = parse(&late_spark_source())
        .unwrap()
        .statements
        .into_iter()
        .find(|statement| {
            matches!(
                statement.command,
                wisp_shader_creator::dsl::Command::Event {
                    timing: wisp_shader_creator::dsl::EventTiming::Offset,
                    ..
                }
            )
        })
        .map(|statement| statement.span)
        .unwrap();

    let times = timeline.event_times_for_span(offset_span);
    assert_eq!(times, vec![0.5]);
    let timing = timeline.timings_for_span(offset_span)[0];
    assert_eq!(timing.cursor_before, 2.0);
    assert_eq!(timing.event_time, Some(0.5));
}

#[test]
fn repeated_event_reports_every_execution_time() {
    let timeline = compile(
        r#"POINT p MATERIAL cyan
REPEAT 3 {
DOWN 1 OVER 1
OFFSET 0 SET POINT p MATERIAL pink
}
"#,
    )
    .unwrap();
    assert_eq!(timeline.events().len(), 3);
    assert_eq!(timeline.events()[0].time, 1.0);
    assert_eq!(timeline.events()[2].time, 3.0);
    let span = timeline.events()[0].span;
    assert_eq!(timeline.event_times_for_span(span).len(), 3);
}

#[test]
fn movement_edits_move_relative_events_and_keep_absolute_events() {
    let short = compile(&late_spark_source()).unwrap();
    assert_eq!(short.events()[0].time, 0.5);
    assert_eq!(short.events()[1].time, 1.5);

    let longer = compile(&late_spark_source().replace("DOWN 10 OVER 2", "DOWN 10 OVER 3")).unwrap();
    assert_eq!(longer.events()[0].time, 1.5);
    assert_eq!(longer.events()[1].time, 1.5);
}

#[test]
fn boundaries_keep_very_short_intervals() {
    let timeline = compile("WAIT 0.00005\nWAIT 1").unwrap();

    assert!(
        timeline
            .boundaries()
            .iter()
            .any(|boundary| (*boundary - 0.00005).abs() < 1e-9),
        "short boundary was dropped: {:?}",
        timeline.boundaries()
    );
}

#[test]
fn a_refused_flight_move_explains_the_event_order_in_czech() {
    use wisp_shader_creator::timeline::explain_event_order_error;

    // The event stays at 1.0 s while its stroke moves with the flight.
    let source = r#"FLIGHT jiskra AT 1.2 LAYER let {
POSE 0 0 1 HEADING 0 1 0 RIGHT 1 0 0
BEGIN_STROKE kometa MATERIAL cyan
FORWARD 0.3 OVER 0.3
END_STROKE
}
AT 1.0 SET STROKE kometa MATERIAL pink
"#;
    let error = compile(source).expect_err("the event runs before its stroke exists");
    let explanation = explain_event_order_error(&error).expect("the failure gets a Czech reason");

    assert!(explanation.contains("dřív, než tento cíl vznikne"));
    assert!(explanation.contains("kometa"));

    // Other failures keep their compiler message.
    assert!(explain_event_order_error("line 1:1: POSE is only allowed inside FLIGHT").is_none());
}
