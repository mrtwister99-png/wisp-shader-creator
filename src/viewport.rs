use glam::{Mat4, Vec2, Vec3};

const FIELD_OF_VIEW: f32 = 45.0_f32.to_radians();
/// Distance change per wheel unit. Kept small so close inspection is precise.
const ZOOM_DISTANCE_PER_SCROLL: f32 = 0.005;
pub const MIN_CAMERA_DISTANCE: f32 = 0.5;
pub const MAX_CAMERA_DISTANCE: f32 = 1000.0;
pub const MIN_CAMERA_PITCH: f32 = -1.45;
pub const MAX_CAMERA_PITCH: f32 = 1.45;
pub const MAX_CAMERA_TARGET: f32 = 1_000_000.0;
pub const MAX_CAMERA_PAN: f32 = 100_000.0;
/// Free-look sensitivity in first person. It only rotates the camera, never
/// the Wisp.
pub const LOOK_RADIANS_PER_PIXEL: f32 = 0.008;
/// Free-look pitch limit, just short of straight up or down.
pub const MAX_LOOK_PITCH: f32 = 1.5;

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
        self.yaw = (self.yaw - delta.x * 0.008 + std::f32::consts::PI)
            .rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        self.pitch = (self.pitch + delta.y * 0.008).clamp(MIN_CAMERA_PITCH, MAX_CAMERA_PITCH);
    }

    pub fn zoom(&mut self, wheel_delta: f32) {
        self.distance = (self.distance - wheel_delta * ZOOM_DISTANCE_PER_SCROLL)
            .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
    }

    pub fn pan_screen(&mut self, delta: Vec2, viewport_size: Vec2) {
        if viewport_size.x > 0.0 && viewport_size.y > 0.0 {
            self.pan =
                (self.pan + delta).clamp(Vec2::splat(-MAX_CAMERA_PAN), Vec2::splat(MAX_CAMERA_PAN));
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

    /// The shared view for orbit rendering and first-person flight.
    pub fn basis(&self) -> ViewBasis {
        ViewBasis {
            position: self.position(),
            forward: self.view_direction(),
            right: self.right(),
            up: self.up(),
            pan: self.pan,
        }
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
        if !center.is_finite()
            || center.abs().max_element() > MAX_CAMERA_TARGET
            || !radius.is_finite()
            || radius > MAX_CAMERA_TARGET
        {
            return false;
        }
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

/// Camera basis used by both the orbit camera and first-person flight. The
/// scene renderer only needs a position and an orthonormal frame, so replay
/// and live flight share exactly one projection.
#[derive(Clone, Copy, Debug)]
pub struct ViewBasis {
    pub position: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub pan: Vec2,
}

impl ViewBasis {
    pub fn from_camera(camera: &Camera) -> Self {
        camera.basis()
    }

    /// First-person basis. The Wisp's `right` axis decides which way is up, so
    /// a full vertical loop keeps a coherent, upside-down horizon.
    pub fn first_person(position: Vec3, heading: Vec3, right: Vec3) -> Self {
        let forward = heading.normalize_or_zero();
        let forward = if forward == Vec3::ZERO {
            Vec3::Y
        } else {
            forward
        };
        let right = right.normalize_or_zero();
        let right = if right == Vec3::ZERO { Vec3::X } else { right };
        let up = right.cross(forward).normalize_or_zero();
        Self {
            position,
            forward,
            right,
            up,
            pan: Vec2::ZERO,
        }
    }

    /// First-person view with a temporary free-look offset. The offset rotates
    /// only the camera basis; the Wisp's pose and heading are untouched.
    pub fn first_person_look(
        position: Vec3,
        heading: Vec3,
        right: Vec3,
        yaw: f32,
        pitch: f32,
    ) -> Self {
        let basis = Self::first_person(position, heading, right);
        let yaw = if yaw.is_finite() { yaw } else { 0.0 };
        let pitch = if pitch.is_finite() {
            pitch.clamp(-MAX_LOOK_PITCH, MAX_LOOK_PITCH)
        } else {
            0.0
        };
        let (sin_yaw, cos_yaw) = yaw.sin_cos();
        let right = (basis.right * cos_yaw - basis.forward * sin_yaw).normalize_or_zero();
        let forward = (basis.forward * cos_yaw + basis.right * sin_yaw).normalize_or_zero();
        let (sin_pitch, cos_pitch) = pitch.sin_cos();
        let forward = (forward * cos_pitch + basis.up * sin_pitch).normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        Self {
            position,
            forward,
            right,
            up,
            pan: Vec2::ZERO,
        }
    }

    pub fn view_direction(&self) -> Vec3 {
        self.forward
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
        let view = Mat4::look_at_rh(self.position, self.position + self.forward, self.up);
        let projection = Mat4::perspective_rh(FIELD_OF_VIEW, aspect_ratio, 0.01, 100_000.0);
        Mat4::from_translation(pan) * projection * view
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
