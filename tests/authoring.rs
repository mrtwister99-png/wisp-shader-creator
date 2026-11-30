use glam::{Vec2, Vec3};
use wisp_shader_creator::authoring::{material_event, repeat_block, EventMode, Gesture};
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
