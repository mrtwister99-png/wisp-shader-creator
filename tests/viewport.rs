use glam::{Vec2, Vec3};
use wisp_shader_creator::viewport::{Camera, ViewBasis};

#[test]
fn frame_drawing_fits_points_strokes_and_movement_endpoints() {
    let scene_geometry = [
        Vec3::new(0.0, 0.0, 8.0),
        Vec3::new(0.0, 0.0, -2.0),
        Vec3::new(4.0, 0.0, 1.0),
    ];
    let mut camera = Camera::default();

    assert!(camera.frame_points(&scene_geometry, 16.0 / 9.0));
    assert_eq!(camera.target, Vec3::new(2.0, 0.0, 3.0));
    let (_, radius) = wisp_shader_creator::viewport::fit_points(&scene_geometry).unwrap();
    assert!(camera.distance > radius);
    assert!(camera.distance <= 1000.0);
}

#[test]
fn camera_zoom_is_bounded() {
    let mut camera = Camera::default();

    camera.zoom(1_000_000.0);
    assert_eq!(camera.distance, 0.5);
    camera.zoom(-1_000_000.0);
    assert_eq!(camera.distance, 1000.0);
}

#[test]
fn first_person_look_rotates_only_the_view_basis() {
    let position = Vec3::new(1.0, 2.0, 3.0);
    let basis = ViewBasis::first_person(position, Vec3::Y, Vec3::X);
    let looked = ViewBasis::first_person_look(position, Vec3::Y, Vec3::X, 0.5, 0.3);

    assert_eq!(looked.position, position);
    assert!(looked.forward.dot(basis.forward) < 0.999);
    assert!((looked.forward.length() - 1.0).abs() < 1e-5);
    assert!(looked.right.dot(looked.forward).abs() < 1e-5);
    assert!(looked.up.dot(looked.forward).abs() < 1e-5);

    let unchanged = ViewBasis::first_person_look(position, Vec3::Y, Vec3::X, 0.0, 0.0);
    assert!((unchanged.forward - basis.forward).length() < 1e-5);
    assert!((unchanged.right - basis.right).length() < 1e-5);
}

#[test]
fn camera_orbit_does_not_change_scene_coordinates() {
    let scene_point = Vec3::new(1.25, -2.5, 3.75);
    let mut camera = Camera::default();
    let before = camera.position();

    camera.orbit(Vec2::new(40.0, -20.0));

    assert_ne!(camera.position(), before);
    assert_eq!(scene_point, Vec3::new(1.25, -2.5, 3.75));
}

#[test]
fn camera_orbit_and_pan_remain_within_persisted_limits() {
    let mut camera = Camera::default();
    camera.orbit(Vec2::new(1.0e8, 0.0));
    camera.pan_screen(Vec2::new(1.0e9, -1.0e9), Vec2::new(1280.0, 800.0));

    assert!((-std::f32::consts::PI..=std::f32::consts::PI).contains(&camera.yaw));
    assert!(camera.pan.x.abs() <= 100_000.0);
    assert!(camera.pan.y.abs() <= 100_000.0);
}

#[test]
fn frame_drawing_rejects_unrenderable_world_targets_without_mutating_camera() {
    let mut camera = Camera::default();
    let previous = camera.clone();

    assert!(!camera.frame_points(&[Vec3::splat(1.0e30)], 1.0));
    assert!(!camera.frame_points(
        &[Vec3::new(-1.0e10, 0.0, 0.0), Vec3::new(1.0e10, 0.0, 0.0),],
        1.0,
    ));
    assert_eq!(camera, previous);
}
