use wisp_shader_creator::{
    dsl::{Command, Direction, TargetKind},
    editor::{EditorModel, TileCategory},
};

#[test]
fn tile_edits_round_trip_through_source() {
    let mut editor = EditorModel::from_source("DOWN 3 OVER 1").unwrap();

    editor
        .edit_command(
            &[0],
            Command::Move {
                direction: Direction::Down,
                distance: 13.75,
                duration: 2.25,
            },
        )
        .unwrap();

    let reparsed = EditorModel::from_source(editor.source()).unwrap();
    assert_eq!(reparsed.program(), editor.program());
    assert!(editor.source().contains("DOWN 13.75 OVER 2.25"));
}

#[test]
fn source_edits_rebuild_nested_repeat_tiles() {
    let mut editor = EditorModel::from_source("WAIT 1").unwrap();

    editor
        .update_source("REPEAT 2 {\nWAIT 1\nREPEAT 3 {\nDOWN 2 OVER 1\n}\n}")
        .unwrap();

    let tiles = editor.tiles();
    assert_eq!(tiles.len(), 4);
    assert!(tiles
        .iter()
        .any(|tile| { tile.path == [0, 1, 0] && tile.category == TileCategory::Move }));
}

#[test]
fn inserting_after_a_nested_tile_stays_inside_its_repeat_block() {
    let mut editor = EditorModel::from_source("REPEAT 2 {\nWAIT 1\n}\nWAIT 4").unwrap();

    editor
        .insert_after(
            &[0, 0],
            Command::Move {
                direction: Direction::Down,
                distance: 13.75,
                duration: 2.25,
            },
        )
        .unwrap();

    let tiles = editor.tiles();
    assert!(tiles.iter().any(|tile| tile.path == [0, 1]));
    assert!(tiles.iter().any(|tile| tile.path == [1]));
    assert!(matches!(
        tiles
            .iter()
            .find(|tile| tile.path == [0, 1])
            .unwrap()
            .command,
        Command::Move {
            distance: 13.75,
            duration: 2.25,
            ..
        }
    ));
}

#[test]
fn inserting_a_complete_stroke_batch_after_selection_keeps_valid_tile_paths() {
    let mut editor = EditorModel::from_source("WAIT 1").unwrap();

    editor
        .insert_after_many(
            &[0],
            vec![
                Command::BeginStroke {
                    name: "ribbon".to_string(),
                    material: "cyan".to_string(),
                },
                Command::Move {
                    direction: Direction::Down,
                    distance: 10.0,
                    duration: 2.0,
                },
                Command::EndStroke,
            ],
        )
        .unwrap();

    let tiles = editor.tiles();
    assert_eq!(tiles.len(), 4);
    assert_eq!(tiles[1].path, [1]);
    assert_eq!(tiles[2].path, [2]);
    assert_eq!(tiles[3].path, [3]);
}

#[test]
fn selected_tile_maps_to_its_source_span() {
    let editor = EditorModel::from_source("# before\nWAIT 2\n").unwrap();
    let tile = &editor.tiles()[0];

    assert_eq!(tile.category, TileCategory::Time);
    assert_eq!(&editor.source()[tile.span.start..tile.span.end], "WAIT 2");
}

#[test]
fn invalid_source_keeps_the_last_valid_program_and_blocks_tile_actions_until_reverted() {
    let mut editor = EditorModel::from_source("WAIT 2").unwrap();
    let last_valid_source = editor.source().to_string();

    assert!(editor.update_source("WAIT unknown").is_err());
    assert_eq!(editor.source(), last_valid_source);
    assert!(editor.has_invalid_draft());
    assert!(editor.delete_command(&[0]).is_err());

    editor.revert_draft();
    assert!(!editor.has_invalid_draft());
    editor.delete_command(&[0]).unwrap();
    assert!(editor.program().statements.is_empty());
}

#[test]
fn move_and_delete_preserve_valid_program_semantics() {
    let mut editor = EditorModel::from_source("WAIT 1\nDOWN 2 OVER 1\nWAIT 3").unwrap();
    editor.move_command(&[1], &[0]).unwrap();

    let commands = editor
        .program()
        .statements
        .iter()
        .map(|statement| &statement.command)
        .collect::<Vec<_>>();
    assert!(matches!(commands[0], Command::Move { .. }));

    editor.delete_command(&[1]).unwrap();
    assert_eq!(editor.program().statements.len(), 2);
}

#[test]
fn tile_fields_accept_custom_distance_and_duration_values() {
    let mut editor = EditorModel::from_source("FORWARD 1 OVER 1").unwrap();
    editor
        .edit_command(
            &[0],
            Command::Move {
                direction: Direction::Forward,
                distance: 13.75,
                duration: 2.25,
            },
        )
        .unwrap();

    let reparsed = EditorModel::from_source(editor.source()).unwrap();
    assert!(matches!(
        reparsed.program().statements[0].command,
        Command::Move {
            distance: 13.75,
            duration: 2.25,
            ..
        }
    ));
}

#[test]
fn late_spark_can_be_rebuilt_through_ast_tile_operations() {
    let mut editor = EditorModel::from_source("").unwrap();
    for command in [
        Command::Layer {
            name: "ink".to_string(),
        },
        Command::Goto {
            x: 0.0,
            y: 0.0,
            z: 8.0,
        },
        Command::Point {
            name: "origin".to_string(),
            material: "cyan".to_string(),
        },
    ] {
        editor.append(command).unwrap();
    }

    editor
        .append_many(vec![
            Command::BeginStroke {
                name: "ribbon".to_string(),
                material: "cyan".to_string(),
            },
            Command::Move {
                direction: Direction::Down,
                distance: 10.0,
                duration: 2.0,
            },
            Command::EndStroke,
        ])
        .unwrap();
    for command in [
        Command::Event {
            timing: wisp_shader_creator::dsl::EventTiming::Offset,
            seconds: -1.5,
            target: wisp_shader_creator::dsl::TargetKind::Point,
            name: "origin".to_string(),
            material: "pink".to_string(),
        },
        Command::Event {
            timing: wisp_shader_creator::dsl::EventTiming::At,
            seconds: 1.5,
            target: wisp_shader_creator::dsl::TargetKind::Stroke,
            name: "ribbon".to_string(),
            material: "pulse".to_string(),
        },
        Command::Wait { seconds: 3.0 },
    ] {
        editor.append(command).unwrap();
    }

    let timeline = wisp_shader_creator::timeline::compile_source(editor.source()).unwrap();
    let half_second = wisp_shader_creator::timeline::evaluate(&timeline, 0.5);
    let one_and_half_seconds = wisp_shader_creator::timeline::evaluate(&timeline, 1.5);
    assert_eq!(timeline.scene_end(), 5.0);
    assert_eq!(half_second.points[0].material, "pink");
    assert_eq!(one_and_half_seconds.strokes[0].material, "pulse");
}

#[test]
fn default_names_stay_unique_for_repeated_palette_clicks() {
    let mut editor = EditorModel::from_source("").unwrap();
    for _ in 0..2 {
        let name = editor.unique_name(TargetKind::Point, "origin");
        editor
            .append(Command::Point {
                name,
                material: "cyan".to_string(),
            })
            .unwrap();
    }
    assert_eq!(
        editor.target_names(TargetKind::Point),
        ["origin", "origin2"]
    );

    let mut editor = EditorModel::from_source("").unwrap();
    for _ in 0..2 {
        let name = editor.unique_name(TargetKind::Stroke, "ribbon");
        editor
            .append_many(vec![
                Command::BeginStroke {
                    name,
                    material: "cyan".to_string(),
                },
                Command::EndStroke,
            ])
            .unwrap();
    }
    assert_eq!(
        editor.target_names(TargetKind::Stroke),
        ["ribbon", "ribbon2"]
    );
}

#[test]
fn empty_stroke_accepts_a_move_before_any_child_exists() {
    let mut editor = EditorModel::from_source("WAIT 1").unwrap();
    editor
        .insert_after_many(
            &[0],
            vec![
                Command::BeginStroke {
                    name: "ribbon".to_string(),
                    material: "cyan".to_string(),
                },
                Command::EndStroke,
            ],
        )
        .unwrap();

    let first = editor
        .insert_into(
            &[1],
            Command::Move {
                direction: Direction::Down,
                distance: 10.0,
                duration: 2.0,
            },
        )
        .unwrap();
    assert_eq!(first, vec![2]);
    assert!(matches!(
        editor.program().statements[2].command,
        Command::Move { .. }
    ));
    assert!(matches!(
        editor.program().statements[3].command,
        Command::EndStroke
    ));
}

#[test]
fn empty_repeat_accepts_a_child_as_its_first_step() {
    let mut editor = EditorModel::from_source("REPEAT 2 {\n}").unwrap();
    let path = editor
        .insert_into(&[0], Command::Wait { seconds: 1.0 })
        .unwrap();
    assert_eq!(path, vec![0, 0]);
    assert_eq!(editor.tiles().len(), 2);
}

#[test]
fn deleting_a_stroke_removes_the_whole_group_atomically() {
    let source = "WAIT 1\nBEGIN_STROKE ribbon MATERIAL cyan\nDOWN 10 OVER 2\nEND_STROKE\nWAIT 3";
    let mut editor = EditorModel::from_source(source).unwrap();

    editor.delete_command(&[3]).unwrap();
    assert_eq!(editor.source(), "WAIT 1\nWAIT 3\n");

    let mut editor = EditorModel::from_source(source).unwrap();
    editor.delete_command(&[1]).unwrap();
    assert_eq!(editor.source(), "WAIT 1\nWAIT 3\n");
}

#[test]
fn moving_a_stroke_moves_its_whole_group() {
    let source = "WAIT 1\nBEGIN_STROKE ribbon MATERIAL cyan\nDOWN 10 OVER 2\nEND_STROKE\nWAIT 3";
    let mut editor = EditorModel::from_source(source).unwrap();

    editor.move_command(&[1], &[4]).unwrap();
    assert_eq!(
        editor.source(),
        "WAIT 1\nWAIT 3\nBEGIN_STROKE ribbon MATERIAL cyan\nDOWN 10 OVER 2\nEND_STROKE\n"
    );
}

#[test]
fn renaming_a_point_updates_its_events_atomically() {
    let source = "POINT origin MATERIAL cyan\nAT 1 SET POINT origin MATERIAL pink";
    let mut editor = EditorModel::from_source(source).unwrap();

    editor
        .rename_target(TargetKind::Point, "origin", "start")
        .unwrap();
    assert!(editor.source().contains("POINT start MATERIAL cyan"));
    assert!(editor.source().contains("SET POINT start MATERIAL pink"));

    let duplicate = "POINT a MATERIAL cyan\nPOINT b MATERIAL cyan";
    let mut editor = EditorModel::from_source(duplicate).unwrap();
    assert!(editor.rename_target(TargetKind::Point, "a", "b").is_err());
    assert_eq!(editor.source(), duplicate);

    editor.move_tile_by(&[0], false).unwrap();
    assert!(editor.source().starts_with("POINT b MATERIAL cyan"));
}
