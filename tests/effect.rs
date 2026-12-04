use glam::Vec3;
use wisp_shader_creator::program::{Project, SPIRAL_AND_SPARK_FLIGHTS};
use wisp_shader_creator::timeline::{compile_source, evaluate};
use wisp_shader_creator::{dsl, effect, persist};

fn created_effect_source() -> String {
    effect::create_effect(
        SPIRAL_AND_SPARK_FLIGHTS,
        &["spirala".to_string(), "jiskra".to_string()],
        "kouzlo",
        Vec3::ZERO,
    )
    .expect("the demo assembly becomes an effect")
}

fn demo_effect_source() -> String {
    let source = created_effect_source();
    effect::insert_placement(&source, "kouzlo", 5.5, Vec3::new(5.0, 0.0, 1.0), 90.0)
        .expect("a second placement is legal")
}

/// The shipped demo is exactly what the editor produces from the flat assembly,
/// so the sample can never drift from the feature.
#[test]
fn the_shipped_demo_is_what_the_editor_makes_from_the_selection() {
    assert_eq!(
        demo_effect_source(),
        Project::spiral_and_spark_effect().source
    );
    assert!(dsl::parse(SPIRAL_AND_SPARK_FLIGHTS).is_ok());
    assert!(dsl::parse(&demo_effect_source()).is_ok());
}

#[test]
fn the_first_placement_reproduces_the_original_scene_exactly() {
    let before = compile_source(SPIRAL_AND_SPARK_FLIGHTS).unwrap();
    let after = compile_source(&created_effect_source()).unwrap();

    assert_eq!(after.scene_end(), before.scene_end());
    for time in [0.0, 0.5, 1.2, 2.0, 2.4] {
        let original = evaluate(&before, time);
        let placed = evaluate(&after, time);
        assert_eq!(placed.strokes.len(), original.strokes.len());
        assert_eq!(placed.points.len(), original.points.len());
        for (left, right) in original.strokes.iter().zip(placed.strokes.iter()) {
            assert_eq!(left.name, right.name);
            assert_eq!(left.material, right.material);
            assert_eq!(left.vertices.len(), right.vertices.len());
            for (a, b) in left.vertices.iter().zip(right.vertices.iter()) {
                assert!(
                    a.position.distance(b.position) < 1e-4,
                    "at {time} s the placed copy moved {} by {}",
                    left.name,
                    a.position.distance(b.position)
                );
            }
        }
    }
}

#[test]
fn a_second_placement_keeps_the_internal_timing_and_gets_its_own_objects() {
    let timeline = compile_source(&demo_effect_source()).unwrap();
    assert_eq!(timeline.flights().len(), 4);

    let spiral_first = timeline.flight_by_key("kouzlo#0/spirala").unwrap();
    let spark_first = timeline.flight_by_key("kouzlo#0/jiskra").unwrap();
    let spiral_second = timeline.flight_by_key("kouzlo#1/spirala").unwrap();
    let spark_second = timeline.flight_by_key("kouzlo#1/jiskra").unwrap();

    assert!((spiral_first.start - 0.0).abs() < 1e-4);
    assert!((spark_first.start - 0.8).abs() < 1e-4);
    assert!((spiral_second.start - 5.5).abs() < 1e-4);
    assert!((spark_second.start - 6.3).abs() < 1e-4);
    assert!(
        (spark_second.start - spiral_second.start - (spark_first.start - spiral_first.start)).abs()
            < 1e-4,
        "the spark keeps its delay behind the spiral"
    );
    assert!(
        (spiral_second.end - spiral_second.start - (spiral_first.end - spiral_first.start)).abs()
            < 1e-4,
        "the copy is not faster or slower"
    );

    // The definition is relative to its origin, so the second placement only
    // moves it and turns it about world Z.
    let first_pose = spiral_first.pose_at(0.0);
    let second_pose = spiral_second.pose_at(spiral_second.start);
    assert!(first_pose.position.distance(Vec3::ZERO) < 1e-4);
    assert!(second_pose.position.distance(Vec3::new(5.0, 0.0, 1.0)) < 1e-4);

    let spark_first_pose = spark_first.pose_at(spark_first.start);
    let spark_second_pose = spark_second.pose_at(spark_second.start);
    assert!(
        spark_second_pose
            .position
            .distance(Vec3::new(5.0, 0.0, 2.0))
            < 1e-4
    );
    assert!(
        spark_second_pose.heading.distance(Vec3::new(
            -spark_first_pose.heading.y,
            spark_first_pose.heading.x,
            0.0
        )) < 1e-4,
        "the placement turns the heading with it"
    );

    // Each copy owns its strokes, and the object of a copy is born with it, so
    // an age-based material starts fresh in both.
    let scopes: Vec<(u32, f32)> = timeline
        .strokes()
        .iter()
        .filter(|stroke| stroke.name == "jiskra_tah")
        .map(|stroke| (stroke.scope, stroke.vertices[0].birth))
        .collect();
    assert_eq!(scopes.len(), 2);
    assert!((scopes[0].1 - 0.8).abs() < 1e-4);
    assert!((scopes[1].1 - 6.3).abs() < 1e-4);
    assert_ne!(scopes[0].0, scopes[1].0);
}

const TWO_COPIES: &str = r#"EFFECT barva {
    FLIGHT tah AT 0 LAYER ink {
        POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0
        BEGIN_STROKE carta MATERIAL cyan
        FORWARD 1 OVER 1
        END_STROKE
        AT 1.2 SET STROKE carta MATERIAL pink
    }
}
PLACE barva AT 0 POS 0 0 0 ROTATE 0
PLACE barva AT 3 POS 0 0 0 ROTATE 0
"#;

#[test]
fn a_material_event_in_one_copy_never_recolors_the_other() {
    let timeline = compile_source(TWO_COPIES).unwrap();
    let times: Vec<f32> = timeline.events().iter().map(|event| event.time).collect();
    assert_eq!(times, vec![1.2, 4.2], "the event follows its placement");

    let state = evaluate(&timeline, 3.5);
    let materials: Vec<(u32, String)> = state
        .strokes
        .iter()
        .filter(|stroke| stroke.name == "carta")
        .map(|stroke| (stroke.scope, stroke.material.clone()))
        .collect();
    assert_eq!(materials.len(), 2);
    assert_eq!(materials[0].1, "pink", "the first copy has its event");
    assert_eq!(materials[1].1, "cyan", "the second copy is untouched");
}

#[test]
fn editing_the_definition_reaches_every_placement() {
    let source = demo_effect_source().replace(
        "BEGIN_STROKE vlakno MATERIAL cyan",
        "BEGIN_STROKE vlakno MATERIAL pulse",
    );
    let timeline = compile_source(&source).unwrap();
    let materials: Vec<&str> = timeline
        .strokes()
        .iter()
        .filter(|stroke| stroke.name == "vlakno")
        .map(|stroke| stroke.material.as_str())
        .collect();
    assert_eq!(materials, vec!["pulse", "pulse"]);
}

#[test]
fn a_flight_that_changes_an_outside_object_is_refused() {
    let source = r#"POINT mimo MATERIAL cyan

FLIGHT kresba AT 0 LAYER ink {
    POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0
    FORWARD 1 OVER 1
    AT 0.5 SET POINT mimo MATERIAL pink
}
"#;
    let error = effect::create_effect(source, &["kresba".to_string()], "efekt", Vec3::ZERO)
        .expect_err("the flight would depend on the rest of the program");
    assert!(error.contains("mimo výběr"), "{error}");
    assert!(
        error.contains("mimo"),
        "the message names the reference: {error}"
    );
    assert_eq!(
        dsl::parse(source).map(|_| ()).ok(),
        Some(()),
        "the original program stays valid"
    );
}

#[test]
fn the_surrounding_program_may_not_reach_into_the_selection() {
    let source = r#"FLIGHT kresba AT 0 LAYER ink {
    POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0
    BEGIN_STROKE tah MATERIAL cyan
    FORWARD 1 OVER 1
    END_STROKE
}

AT 1.5 SET STROKE tah MATERIAL pink
"#;
    let error = effect::create_effect(source, &["kresba".to_string()], "efekt", Vec3::ZERO)
        .expect_err("the outside event points into the selection");
    assert!(error.contains("mimo výběr"), "{error}");
    assert!(
        error.contains("tah"),
        "the message names the stroke: {error}"
    );
}

#[test]
fn a_bad_effect_name_is_refused_in_czech() {
    let error = effect::create_effect(SPIRAL_AND_SPARK_FLIGHTS, &[], "kouzlo", Vec3::ZERO)
        .expect_err("an empty selection is not an effect");
    assert!(error.contains("aspoň jeden průlet"), "{error}");

    let error = effect::create_effect(
        SPIRAL_AND_SPARK_FLIGHTS,
        &["spirala".to_string()],
        "",
        Vec3::ZERO,
    )
    .expect_err("an empty name is refused");
    assert!(error.contains("prázdný"), "{error}");

    let error = effect::create_effect(
        SPIRAL_AND_SPARK_FLIGHTS,
        &["spirala".to_string()],
        "kouzlo 2",
        Vec3::ZERO,
    )
    .expect_err("a name with a space is refused");
    assert!(error.contains("podtržítko"), "{error}");
}

#[test]
fn the_effect_origin_becomes_the_default_placement() {
    let source = effect::create_effect(
        SPIRAL_AND_SPARK_FLIGHTS,
        &["spirala".to_string(), "jiskra".to_string()],
        "kouzlo",
        Vec3::new(2.0, 0.0, -1.0),
    )
    .unwrap();
    let placements = effect::placements(&dsl::parse(&source).unwrap().statements);
    assert_eq!(placements.len(), 1);
    assert_eq!(placements[0].position, [2.0, 0.0, -1.0]);
    assert_eq!(placements[0].start, 0.0);

    // The assembly is measured from the origin, so the first placement still
    // shows it exactly where it was: at its original world position.
    let timeline = compile_source(&source).unwrap();
    let spiral = timeline.flight_by_key("kouzlo#0/spirala").unwrap();
    assert!(spiral.pose_at(0.0).position.distance(Vec3::ZERO) < 1e-4);
}

#[test]
fn definitions_and_placements_survive_saving_and_loading() {
    let directory = std::env::temp_dir().join(format!("wisp-effect-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("kouzlo.json");

    let project = Project::spiral_and_spark_effect();
    persist::write_project(&path, &project).unwrap();
    let loaded = persist::read_project(&path).unwrap();
    assert_eq!(loaded.source, project.source);
    let before = compile_source(&project.source).unwrap();
    let after = compile_source(&loaded.source).unwrap();
    let keys = |timeline: &wisp_shader_creator::timeline::Timeline| {
        timeline
            .flights()
            .iter()
            .map(|flight| (flight.key.clone(), flight.start))
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(&after), keys(&before));
    assert_eq!(after.scene_end(), before.scene_end());

    // An older project has no effect and must load unchanged.
    let legacy = directory.join("late-spark.json");
    persist::write_project(&legacy, &Project::late_spark()).unwrap();
    let reopened = persist::read_project(&legacy).unwrap();
    let timeline = compile_source(&reopened.source).unwrap();
    assert!(timeline.flights().is_empty());
    assert_eq!(timeline.scene_end(), 5.0);

    std::fs::remove_file(&path).ok();
    std::fs::remove_file(&legacy).ok();
    std::fs::remove_dir(&directory).ok();
}
