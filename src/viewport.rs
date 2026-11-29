use glam::{Mat4, Vec2, Vec3};

const FIELD_OF_VIEW: f32 = 45.0_f32.to_radians();
const MIN_CAMERA_DISTANCE: f32 = 0.5;
const MAX_CAMERA_DISTANCE: f32 = 1000.0;
const MIN_CAMERA_PITCH: f32 = -1.45;
const MAX_CAMERA_PITCH: f32 = 1.45;

#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,
    pub pan: Vec2,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: -0.75,
            pitch: 0.55,
            distance: 16.0,
            target: Vec3::ZERO,
            pan: Vec2::ZERO,
        }
    }
}

impl Camera {
    pub fn orbit(&mut self, delta: Vec2) {
        self.yaw -= delta.x * 0.008;
        self.pitch = (self.pitch + delta.y * 0.008).clamp(MIN_CAMERA_PITCH, MAX_CAMERA_PITCH);
    }

    pub fn zoom(&mut self, wheel_delta: f32) {
        self.distance =
            (self.distance - wheel_delta * 0.02).clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
    }

    pub fn pan_screen(&mut self, delta: Vec2, viewport_size: Vec2) {
        if viewport_size.x > 0.0 && viewport_size.y > 0.0 {
            self.pan += delta;
        }
    }

    pub fn position(&self) -> Vec3 {
        let horizontal_distance = self.distance * self.pitch.cos();
        self.target
            + Vec3::new(
                self.yaw.sin() * horizontal_distance,
                -self.yaw.cos() * horizontal_distance,
                self.distance * self.pitch.sin(),
            )
    }

    pub fn view_direction(&self) -> Vec3 {
        (self.target - self.position()).normalize_or_zero()
    }

    pub fn right(&self) -> Vec3 {
        self.view_direction().cross(Vec3::Z).normalize_or_zero()
    }

    pub fn up(&self) -> Vec3 {
        self.right()
            .cross(self.view_direction())
            .normalize_or_zero()
    }

    pub fn view_projection(&self, aspect_ratio: f32, viewport_size: Vec2) -> Mat4 {
        let aspect_ratio = if aspect_ratio.is_finite() && aspect_ratio > 0.0 {
            aspect_ratio
        } else {
            1.0
        };
        let pan = if viewport_size.x.is_finite()
            && viewport_size.y.is_finite()
            && viewport_size.x > 0.0
            && viewport_size.y > 0.0
        {
            Vec3::new(
                2.0 * self.pan.x / viewport_size.x,
                -2.0 * self.pan.y / viewport_size.y,
                0.0,
            )
        } else {
            Vec3::ZERO
        };
        let view = Mat4::look_at_rh(self.position(), self.target, Vec3::Z);
        let projection = Mat4::perspective_rh(FIELD_OF_VIEW, aspect_ratio, 0.01, 100_000.0);
        Mat4::from_translation(pan) * projection * view
    }

    pub fn frame_points(&mut self, points: &[Vec3], aspect_ratio: f32) -> bool {
        let Some((center, radius)) = fit_points(points) else {
            return false;
        };
        let aspect_ratio = if aspect_ratio.is_finite() && aspect_ratio > 0.0 {
            aspect_ratio
        } else {
            1.0
        };
        let horizontal_fov = 2.0 * ((FIELD_OF_VIEW * 0.5).tan() * aspect_ratio).atan();
        let limiting_half_fov = (FIELD_OF_VIEW.min(horizontal_fov)) * 0.5;
        self.target = center;
        self.distance = (radius / limiting_half_fov.sin() * 1.15)
            .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
        self.pan = Vec2::ZERO;
        true
    }
}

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
