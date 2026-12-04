use glam::{Vec2, Vec3};
use wisp_shader_creator::authoring::{
    material_event, repeat_block, EventMode, Gesture, SAMPLE_SECONDS,
};
use wisp_shader_creator::dsl::{Command, Direction, TargetKind};
use wisp_shader_creator::editor::EditorModel;
use wisp_shader_creator::timeline::{compile_source, evaluate, Pose};

fn program_with_stroke(commands: Vec<Command>) -> String {
    let mut editor = EditorModel::from_source("").unwrap();
    editor
        .append_many(vec![
            Command::BeginStroke {
                name: "flight".to_string(),
                material: "cyan".to_string(),
            },
            Command::EndStroke,
        ])
        .unwrap();
    editor.insert_into_many(&[0], commands).unwrap();
    editor.source().to_string()
}

/// The first steering command in the saved program, with the flight time that
/// was written before it.
fn turn_offset(commands: &[Command]) -> f32 {
    let mut offset = 0.0;
    for command in commands {
        match command {
            Command::Move { duration, .. } => offset += duration,
            Command::Yaw { .. } | Command::Pitch { .. } => return offset,
            _ => {}
        }
    }
    f32::INFINITY
}

fn straight_then_turn(frames: &[(f32, Vec2)]) -> (Vec<Command>, Pose) {
    let mut gesture = Gesture::new(Pose::default(), Some(Direction::Forward));
    for (dt, mouse) in frames {
        gesture.advance(*dt, *mouse);
    }
    let pose = gesture.pose();
    (gesture.finish(), pose)
}

#[test]
fn a_turn_never_moves_the_straight_flight_that_came_before_it() {
    // One second straight, then a quarter turn to the left, then straight on.
    let mut frames = vec![(0.1_f32, Vec2::ZERO); 10];
    frames.push((0.1, Vec2::new(-450.0, 0.0)));
    frames.extend(vec![(0.1_f32, Vec2::ZERO); 5]);
    let (commands, live_end) = straight_then_turn(&frames);

    assert!(
        turn_offset(&commands) >= 0.9,
        "the turn must be written after the flight that preceded it, got {commands:?}"
    );

    let timeline = compile_source(&program_with_stroke(commands.clone())).unwrap();
    for time in [0.25_f32, 0.5, 0.75, 1.0] {
        let pose = timeline.pose_at(time);
        assert!(
            pose.position.distance(Vec3::new(0.0, time, 0.0)) < 1e-4,
            "the turn changed the already flown segment at {time} s: {}",
            pose.position
        );
        assert!(pose.heading.dot(Vec3::Y) > 0.9999);
    }
    let after_turn = timeline.pose_at(1.6);
    assert!(
        after_turn.heading.dot(Vec3::Y) < 0.99,
        "the turn must change the heading after it was made"
    );
    assert!(
        timeline.pose_at(1.6).position.distance(live_end.position) < 0.05,
        "the replay must end where the live flight ended"
    );
}

#[test]
fn the_same_timed_input_replays_identically_at_different_frame_rates() {
    let mut fine = vec![(0.1_f32, Vec2::ZERO); 10];
    fine.push((0.1, Vec2::new(-450.0, 0.0)));
    fine.extend(vec![(0.1_f32, Vec2::ZERO); 10]);

    // One 0.45 s frame (four and a half samples) carries the turn.
    let mut coarse = vec![(0.1_f32, Vec2::ZERO); 10];
    coarse.push((0.45, Vec2::new(-450.0, 0.0)));
    coarse.extend(vec![(0.1_f32, Vec2::ZERO); 5]);

    let (fine_commands, fine_end) = straight_then_turn(&fine);
    let (coarse_commands, coarse_end) = straight_then_turn(&coarse);
    let fine_timeline = compile_source(&program_with_stroke(fine_commands.clone())).unwrap();
    let coarse_timeline = compile_source(&program_with_stroke(coarse_commands)).unwrap();

    for timeline in [&fine_timeline, &coarse_timeline] {
        for time in [0.25_f32, 0.5, 0.75, 1.0] {
            let pose = timeline.pose_at(time);
            assert!(
                pose.position.distance(Vec3::new(0.0, time, 0.0)) < 1e-4,
                "a long frame must not backfill the turn into the first second: {time} s -> {}",
                pose.position
            );
        }
    }
    assert!(
        (fine_timeline.scene_end() - 2.1).abs() < 0.05,
        "total duration must match the timed input, got {}",
        fine_timeline.scene_end()
    );
    assert!(
        (coarse_timeline.scene_end() - 1.95).abs() < 0.1,
        "the long frame must keep the total duration, got {}",
        coarse_timeline.scene_end()
    );
    assert!(fine_timeline.pose_at(1.55).heading.dot(Vec3::Y) < 0.99);
    assert!(coarse_timeline.pose_at(1.9).heading.dot(Vec3::Y) < 0.99);
    assert!(
        fine_end.heading.dot(coarse_end.heading) > 0.9999,
        "both layouts must end on the same heading"
    );
}

#[test]
fn a_straight_hold_grows_the_live_trail_before_the_key_is_released() {
    let mut gesture = Gesture::new(Pose::default(), Some(Direction::Forward));
    for _ in 0..5 {
        gesture.advance(0.1, Vec2::ZERO);
    }

    let live = gesture.snapshot();
    let distance: f32 = live
        .iter()
        .map(|command| match command {
            Command::Move { distance, .. } => *distance,
            _ => 0.0,
        })
        .sum();
    assert!(
        (distance - 0.5).abs() < 1e-4,
        "the preview must already contain the held flight: {live:?}"
    );

    let finished = gesture.finish();
    assert_eq!(finished.len(), 1, "a straight hold is one movement command");
    match finished[0] {
        Command::Move {
            distance, duration, ..
        } => {
            assert!((distance - 0.5).abs() < 1e-4);
            assert!((duration - 0.5).abs() < 1e-4);
        }
        ref other => panic!("expected one movement, got {other:?}"),
    }
}

#[test]
fn a_holding_flight_is_sampled_on_a_fixed_grid() {
    let mut gesture = Gesture::new(Pose::default(), Some(Direction::Forward));
    gesture.advance(0.05, Vec2::ZERO);
    let early = gesture.snapshot();
    gesture.advance(0.05, Vec2::new(0.0, 1.0));
    let sampled = gesture.snapshot();
    let preview_time: f32 = sampled
        .iter()
        .map(|command| match command {
            Command::Move { duration, .. } => *duration,
            _ => 0.0,
        })
        .sum();
    assert!((preview_time - 0.1).abs() < 1e-4);
    assert!(!early.is_empty());
    assert!(preview_time + SAMPLE_SECONDS <= gesture.elapsed() + SAMPLE_SECONDS);
}

#[test]
fn a_full_vertical_loop_replays_from_source_with_the_same_path_and_heading() {
    let mut gesture = Gesture::new(Pose::default(), Some(Direction::Forward));
    let mut live = Vec::new();
    for _ in 0..60 {
        // Pulling the mouse toward the user raises the nose, every 0.1 s.
        gesture.advance(0.1, Vec2::new(0.0, 30.0));
        live.push(gesture.pose());
    }
    let commands = gesture.finish();
    assert!(!commands.is_empty());
    let source = program_with_stroke(commands);
    let timeline = compile_source(&source).unwrap();

    assert!(
        (timeline.scene_end() - 6.0).abs() < 0.01,
        "total duration must be preserved"
    );
    let top = live
        .iter()
        .map(|pose| pose.position.z)
        .fold(f32::NEG_INFINITY, f32::max);
    let inverted = live.iter().any(|pose| pose.heading.z < -0.5);
    assert!(top > 1.5, "the loop must climb, top was {top}");
    assert!(inverted, "the Wisp must fly over the top upside down");

    for (index, expected) in live.iter().enumerate() {
        let time = (index + 1) as f32 * 0.1 - 0.001;
        let replay = timeline.pose_at(time);
        assert!(
            replay.position.distance(expected.position) < 0.05,
            "position drifted at {time} s: {} vs {}",
            replay.position,
            expected.position
        );
        assert!(
            replay.heading.dot(expected.heading) > 0.999,
            "heading drifted at {time} s"
        );
    }
    let end = timeline.end_pose();
    assert!(
        end.position.length() < 0.2,
        "a full loop returns to its start"
    );
    assert!(end.heading.dot(Vec3::Y) > 0.99);
}

#[test]
fn flight_sampling_is_identical_at_different_frame_rates() {
    let mut slow = Gesture::new(Pose::default(), Some(Direction::Forward));
    for _ in 0..20 {
        slow.advance(0.1, Vec2::new(0.0, 3.0));
    }
    let slow_pose = slow.pose();
    let slow_commands = slow.finish();

    let mut fast = Gesture::new(Pose::default(), Some(Direction::Forward));
    for _ in 0..40 {
        fast.advance(0.05, Vec2::new(0.0, 1.5));
    }
    let fast_pose = fast.pose();
    let fast_commands = fast.finish();

    assert!(
        slow_pose.position.distance(fast_pose.position) < 2e-2,
        "slow {:?} fast {:?} commands {} vs {}",
        slow_pose.position,
        fast_pose.position,
        slow_commands.len(),
        fast_commands.len()
    );
    assert!(slow_pose.heading.dot(fast_pose.heading) > 0.99999);
    assert_eq!(slow_commands.len(), fast_commands.len());
}

#[test]
fn repeated_curved_flight_continues_from_the_previous_pass() {
    let mut gesture = Gesture::new(Pose::default(), Some(Direction::Forward));
    for _ in 0..10 {
        gesture.advance(0.1, Vec2::new(12.0, 20.0));
    }
    let body = gesture.finish();
    let repeat = repeat_block(3, body).unwrap();

    let mut editor = EditorModel::from_source("").unwrap();
    editor
        .append_many(vec![
            Command::BeginStroke {
                name: "curve".to_string(),
                material: "cyan".to_string(),
            },
            Command::EndStroke,
        ])
        .unwrap();
    editor.insert_into_many(&[0], vec![repeat]).unwrap();
    let timeline = compile_source(editor.source()).unwrap();

    let first_end = timeline.pose_at(1.0);
    let second_end = timeline.pose_at(2.0);
    let third_end = timeline.pose_at(3.0);
    assert!(
        first_end.heading.dot(Vec3::Y) < 0.999,
        "the pass must curve"
    );
    assert!(
        second_end.position.distance(first_end.position) > 0.2,
        "the second pass must continue from the first, not restart it"
    );
    assert!(
        third_end.position.distance(second_end.position) > 0.2,
        "every pass starts where the previous one ended"
    );
    assert!(
        timeline
            .pose_at(1.0)
            .heading
            .dot(timeline.pose_at(2.0).heading)
            < 0.999
    );
}

#[test]
fn an_earlier_material_event_resolves_relative_to_the_drawing_cursor() {
    let mut editor = EditorModel::from_source("POINT origin MATERIAL cyan\nWAIT 2").unwrap();
    let event = material_event(EventMode::Before, 1.5, TargetKind::Point, "origin", "pink");
    editor.append(event).unwrap();
    let timeline = compile_source(editor.source()).unwrap();

    let event_time = timeline.events()[0].time;
    assert!((event_time - 0.5).abs() < 1e-4);
    assert_eq!(evaluate(&timeline, 0.5).point_material("origin"), "pink");
    assert_eq!(evaluate(&timeline, 0.25).point_material("origin"), "cyan");
    assert!(
        !editor.source().contains("WAIT 3"),
        "opening the form must not add an implicit wait"
    );
}

#[test]
fn absolute_and_later_material_events_use_the_right_timing() {
    let mut absolute = EditorModel::from_source("POINT origin MATERIAL cyan\nWAIT 2").unwrap();
    absolute
        .append(material_event(
            EventMode::At,
            2.0,
            TargetKind::Point,
            "origin",
            "pink",
        ))
        .unwrap();
    let timeline = compile_source(absolute.source()).unwrap();
    assert_eq!(timeline.events()[0].time, 2.0);

    let mut later = EditorModel::from_source("POINT origin MATERIAL cyan\nWAIT 2").unwrap();
    later
        .append(material_event(
            EventMode::After,
            1.5,
            TargetKind::Point,
            "origin",
            "pink",
        ))
        .unwrap();
    let timeline = compile_source(later.source()).unwrap();
    assert!((timeline.events()[0].time - 3.5).abs() < 1e-4);
}
