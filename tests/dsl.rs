use wisp_shader_creator::dsl::{parse, Command, Direction, EventTiming, TargetKind};

#[test]
fn parses_all_commands_and_keeps_nested_repeats_in_the_ast() {
    let program = parse(
        r#"LAYER ink
GOTO 1 2 3
POINT origin MATERIAL cyan
BEGIN_STROKE ribbon MATERIAL cyan
FORWARD 2.5 OVER 0.25
UP 1 OVER 0.5
DOWN 1 OVER 0.5
YAW 90
PITCH 12
WAIT 1
END_STROKE
REPEAT 2 {
    REPEAT 3 {
        FORWARD 0.5 OVER 0.05
    }
}
AT 1.5 SET LAYER ink MATERIAL pink
OFFSET -1.5 SET POINT origin MATERIAL pink
"#,
    )
    .unwrap();

    assert!(matches!(
        program.statements[0].command,
        Command::Layer { ref name } if name == "ink"
    ));
    assert!(matches!(
        program.statements[1].command,
        Command::Goto { x, y, z } if x == 1.0 && y == 2.0 && z == 3.0
    ));
    assert!(matches!(
        program.statements[4].command,
        Command::Move {
            direction: Direction::Forward,
            distance,
            duration
        } if distance == 2.5 && duration == 0.25
    ));
    let Command::Repeat { count, body } = &program.statements[11].command else {
        panic!("expected outer repeat");
    };
    assert_eq!(*count, 2);
    let Command::Repeat {
        count: inner_count,
        body: inner_body,
    } = &body[0].command
    else {
        panic!("expected nested repeat");
    };
    assert_eq!(*inner_count, 3);
    assert!(matches!(
        inner_body[0].command,
        Command::Move {
            direction: Direction::Forward,
            ..
        }
    ));
    assert_eq!(program.statements[12].span.line, 17);
    assert!(matches!(
        program.statements[12].command,
        Command::Event {
            timing: EventTiming::At,
            target: TargetKind::Layer,
            ..
        }
    ));
    assert!(matches!(
        program.statements[13].command,
        Command::Event {
            timing: EventTiming::Offset,
            target: TargetKind::Point,
            ..
        }
    ));
}

#[test]
fn supports_comments_and_fractional_numeric_values() {
    let program = parse(
        "GOTO 0.25 1.5 -2.75 // fractional coordinates\nDOWN 3.125 OVER 0.05 # fractional move\n",
    )
    .unwrap();

    assert!(matches!(
        program.statements[0].command,
        Command::Goto { x, y, z } if x == 0.25 && y == 1.5 && z == -2.75
    ));
    assert!(matches!(
        program.statements[1].command,
        Command::Move {
            direction: Direction::Down,
            distance,
            duration
        } if distance == 3.125 && duration == 0.05
    ));
}

#[test]
fn rejects_non_finite_numbers_and_negative_durations_with_locations() {
    for source in ["GOTO NaN 0 0", "WAIT inf", "DOWN 1 OVER -0.5"] {
        let errors = parse(source).unwrap_err();
        assert_eq!(errors[0].span.line, 1);
        assert!(errors[0].span.column > 0);
    }
}

#[test]
fn rejects_goto_while_a_stroke_is_open() {
    let errors = parse("BEGIN_STROKE line MATERIAL cyan\nGOTO 0 0 0\nEND_STROKE").unwrap_err();
    assert!(errors[0].message.contains("GOTO"));
    assert_eq!(errors[0].span.line, 2);
}

#[test]
fn rejects_duplicate_names_for_points_and_strokes() {
    let errors = parse("POINT mark MATERIAL cyan\nPOINT mark MATERIAL pink").unwrap_err();
    assert!(errors[0].message.contains("duplicate POINT"));
}

#[test]
fn reports_invalid_repeat_counts_braces_expansion_and_geometry_limits() {
    for source in [
        "REPEAT 0 {\nWAIT 0\n}",
        "REPEAT 10001 {\nWAIT 0\n}",
        "REPEAT 1.5 {\nWAIT 0\n}",
        "REPEAT 2\nWAIT 0\n}",
        "REPEAT 2 {\nWAIT 0",
        "}\n",
    ] {
        assert!(parse(source).is_err(), "accepted invalid source: {source}");
    }

    let mut excessive_expansion = String::new();
    for _ in 0..6 {
        excessive_expansion.push_str("REPEAT 10 {\n");
    }
    excessive_expansion.push_str("WAIT 0\n");
    for _ in 0..6 {
        excessive_expansion.push_str("}\n");
    }
    assert!(parse(&excessive_expansion).unwrap_err()[0]
        .message
        .contains("expanded command limit"));

    let excessive_geometry = r#"BEGIN_STROKE long MATERIAL cyan
REPEAT 1000 {
DOWN 1 OVER 20
}
END_STROKE
"#;
    assert!(parse(excessive_geometry).unwrap_err()[0]
        .message
        .contains("geometry limit"));
}
