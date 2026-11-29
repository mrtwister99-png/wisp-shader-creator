use glam::Vec3;

pub fn fit_points(points: &[Vec3]) -> Option<(Vec3, f32)> {
    let first = *points.first()?;
    let (min, max) = points
        .iter()
        .skip(1)
        .fold((first, first), |(min, max), point| {
            (min.min(*point), max.max(*point))
        });
    let center = (min + max) * 0.5;
    let radius = points
        .iter()
        .map(|point| point.distance(center))
        .fold(0.0_f32, f32::max);
    Some((center, radius.max(0.5)))
}
