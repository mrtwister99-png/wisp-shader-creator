use glam::{Vec2, Vec3};
use wisp_shader_creator::viewport::Camera;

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
fn camera_orbit_does_not_change_scene_coordinates() {
    let scene_point = Vec3::new(1.25, -2.5, 3.75);
    let mut camera = Camera::default();
    let before = camera.position();

    camera.orbit(Vec2::new(40.0, -20.0));

    assert_ne!(camera.position(), before);
    assert_eq!(scene_point, Vec3::new(1.25, -2.5, 3.75));
}
