use glam::Vec3;
use wisp_shader_creator::program::{
    remove_source_command, reorder_source_command, CameraSettings, Project,
};
use wisp_shader_creator::timeline::compile_source;
use wisp_shader_creator::viewport::fit_points;

#[test]
fn moving_a_command_reorders_source_without_dropping_other_lines() {
    let source = "LAYER ink\nGOTO 0 0 8\nPOINT origin MATERIAL cyan\n";

    assert_eq!(
        reorder_source_command(source, 1, 2).unwrap(),
        "LAYER ink\nPOINT origin MATERIAL cyan\nGOTO 0 0 8\n"
    );
}

#[test]
fn frame_drawing_centers_and_fits_the_full_world_bounds() {
    let points = [
        Vec3::new(0.0, 0.0, 8.0),
        Vec3::new(0.0, 0.0, -2.0),
        Vec3::new(4.0, 0.0, 1.0),
    ];

    let (center, radius) = fit_points(&points).unwrap();
    assert_eq!(center, Vec3::new(2.0, 0.0, 3.0));
    assert!((radius - Vec3::new(2.0, 0.0, 5.0).length()).abs() < 0.001);
}

#[test]
fn deleting_a_command_preserves_the_remaining_source() {
    let source = "LAYER ink\nGOTO 0 0 8\nPOINT origin MATERIAL cyan\n";

    assert_eq!(
        remove_source_command(source, 1).unwrap(),
        "LAYER ink\nPOINT origin MATERIAL cyan\n"
    );
}

#[test]
fn project_round_trip_preserves_camera_settings() {
    let mut project = Project::late_spark();
    project.camera = CameraSettings {
        yaw: 0.25,
        pitch: -0.5,
        distance: 23.0,
        target: [1.0, 2.0, 3.0],
        pan: [4.0, 5.0],
    };

    let encoded = serde_json::to_string(&project).unwrap();
    let decoded: Project = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded.camera, project.camera);
    assert_eq!(decoded.source, project.source);
    assert_eq!(decoded.materials.len(), project.materials.len());
    assert_eq!(decoded.materials[0].name, project.materials[0].name);
    assert_eq!(decoded.materials[0].source, project.materials[0].source);
    assert_eq!(
        decoded.layer_visibility.len(),
        project.layer_visibility.len()
    );
    assert_eq!(
        decoded.layer_visibility[0].name,
        project.layer_visibility[0].name
    );
    assert_eq!(
        decoded.layer_visibility[0].visible,
        project.layer_visibility[0].visible
    );
}

#[test]
fn late_spark_and_helix_projects_compile_to_expected_scene_ends() {
    let late_spark = compile_source(&Project::late_spark().source).unwrap();
    let neon_helix = compile_source(&Project::neon_helix().source).unwrap();

    assert_eq!(late_spark.scene_end(), 5.0);
    assert!((neon_helix.scene_end() - 5.6).abs() < 0.001);
}

#[test]
fn older_projects_without_camera_use_camera_defaults() {
    let project: Project = serde_json::from_str(
        r#"{"version":1,"name":"old","source":"","materials":[],"layer_visibility":[]}"#,
    )
    .unwrap();

    assert_eq!(project.camera, CameraSettings::default());
}

#[test]
fn camera_settings_reject_non_finite_or_non_positive_values() {
    let mut camera = CameraSettings::default();
    camera.distance = 0.0;
    assert!(camera.validate().is_err());

    camera.distance = 10.0;
    camera.target[1] = f32::NAN;
    assert!(camera.validate().is_err());
}

#[test]
fn camera_settings_reject_values_outside_render_safe_bounds() {
    let mut camera = CameraSettings::default();
    camera.target[0] = 1.0e30;
    assert!(camera.validate().is_err());

    camera.target[0] = 0.0;
    camera.pan[1] = 1.0e30;
    assert!(camera.validate().is_err());

    camera.pan[1] = 0.0;
    camera.yaw = 10_000.0;
    assert!(camera.validate().is_err());

    camera.yaw = 0.0;
    camera.pitch = 1.6;
    assert!(camera.validate().is_err());

    camera.pitch = 0.0;
    camera.distance = 1001.0;
    assert!(camera.validate().is_err());
}
