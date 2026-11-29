use glam::Vec3;
use wisp_shader_creator::program::reorder_source_command;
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
