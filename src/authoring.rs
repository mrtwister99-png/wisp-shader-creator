//! Keyboard and first-person authoring.
//!
//! Flight and keyboard authoring always produce ordinary DSL commands, so the
//! program can be reproduced from the saved source. A gesture is sampled on a
//! fixed scene-time grid instead of per rendered frame or per mouse event.
//!
//! Documented tolerances: curved movement is emitted in [`SAMPLE_SECONDS`]
//! slices, so a replayed path may differ from the live pose by at most
//! `FLIGHT_SPEED * SAMPLE_SECONDS` (0.1 scene units) between samples. The
//! endpoint, total duration and final heading are exact.
//!
//! A steering input never moves an earlier part of the flight: the rotation is
//! attributed to the first sample boundary at or after the frame in which it
//! arrived, and every window before that is written with the heading that was
//! actually flown. Window boundaries are absolute multiples of
//! [`SAMPLE_SECONDS`], so the emitted program does not depend on how the input
//! frames were split.

use crate::dsl::{Command, Direction, EventTiming, SourceSpan, Statement, TargetKind, MAX_REPEAT};
use crate::editor::{EditorError, EditorModel};
use crate::timeline::Pose;
use glam::Vec2;

/// A short press inserts the one-unit, one-second preset; a longer press is a
/// continuous flight gesture.
pub const TAP_SECONDS: f32 = 0.2;
/// Scene units per second while a translation key is held.
pub const FLIGHT_SPEED: f32 = 1.0;
/// Gesture sampling step in scene seconds.
pub const SAMPLE_SECONDS: f32 = 0.1;
/// Mouse steering sensitivity. Vertical input is inverted for the mouse only.
pub const MOUSE_DEGREES_PER_PIXEL: f32 = 0.2;

/// Where keyboard and flight authoring writes new commands.
#[derive(Clone, Debug, PartialEq)]
pub enum Destination {
    End,
    Stroke(Vec<usize>),
}

impl Destination {
    pub fn label(&self, editor: &EditorModel) -> String {
        match self {
            Destination::End => "konec programu".to_string(),
            Destination::Stroke(path) => {
                let name = editor
                    .tiles()
                    .into_iter()
                    .find(|tile| &tile.path == path)
                    .and_then(|tile| match tile.command {
                        Command::BeginStroke { name, .. } => Some(name),
                        _ => None,
                    });
                match name {
                    Some(name) => format!("uvnitř tahu {name}"),
                    None => "uvnitř tahu".to_string(),
                }
            }
        }
    }

    pub fn insert(
        &self,
        editor: &mut EditorModel,
        commands: Vec<Command>,
    ) -> Result<Option<Vec<usize>>, EditorError> {
        if commands.is_empty() {
            return Ok(None);
        }
        let path = match self {
            Destination::End => editor.append_many(commands)?,
            Destination::Stroke(path) => editor.insert_into_many(path, commands)?,
        };
        Ok((!path.is_empty()).then_some(path))
    }
}

/// The one-unit movement a short tap inserts.
pub fn move_tap(direction: Direction) -> Command {
    Command::Move {
        direction,
        distance: 1.0,
        duration: 1.0,
    }
}

pub fn yaw_tap(left: bool) -> Command {
    Command::Yaw {
        degrees: if left { 15.0 } else { -15.0 },
    }
}

pub fn nose_tap(up: bool) -> Command {
    Command::Pitch {
        degrees: if up { 15.0 } else { -15.0 },
    }
}

/// Absolute (`AT`), earlier (`OFFSET` negative) or later (`OFFSET` positive).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventMode {
    At,
    Before,
    After,
}

impl EventMode {
    pub fn from_command(timing: EventTiming, seconds: f32) -> Self {
        match timing {
            EventTiming::At => EventMode::At,
            EventTiming::Offset if seconds < 0.0 => EventMode::Before,
            EventTiming::Offset => EventMode::After,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            EventMode::At => "V čase",
            EventMode::Before => "O … dříve",
            EventMode::After => "O … později",
        }
    }
}

/// Builds a material event. `magnitude` is never negative; `Before` turns it
/// into a negative `OFFSET`, `At` uses it as an absolute scene time.
pub fn material_event(
    mode: EventMode,
    magnitude: f32,
    target: TargetKind,
    name: &str,
    material: &str,
) -> Command {
    let magnitude = magnitude.abs();
    let (timing, seconds) = match mode {
        EventMode::At => (EventTiming::At, magnitude),
        EventMode::Before => (EventTiming::Offset, -magnitude),
        EventMode::After => (EventTiming::Offset, magnitude),
    };
    Command::Event {
        timing,
        seconds,
        target,
        name: name.to_string(),
        material: material.to_string(),
    }
}

/// Wraps commands into statements for a block body. The source spans are
/// placeholders: the editor rewrites the whole source from the parsed program.
pub fn statements(commands: Vec<Command>) -> Vec<Statement> {
    let span = SourceSpan {
        start: 0,
        end: 0,
        line: 1,
        column: 1,
    };
    commands
        .into_iter()
        .map(|command| Statement { command, span })
        .collect()
}

/// One editable `REPEAT` block. The count is the total number of executions.
pub fn repeat_block(count: usize, body: Vec<Command>) -> Result<Command, String> {
    if body.is_empty() {
        return Err("Vzor je prázdný. Zaznamenejte alespoň jeden pohyb.".to_string());
    }
    if !(1..=MAX_REPEAT).contains(&count) {
        return Err(format!("Počet opakování musí být 1 až {MAX_REPEAT}."));
    }
    let span = SourceSpan {
        start: 0,
        end: 0,
        line: 1,
        column: 1,
    };
    let body = body
        .into_iter()
        .map(|command| Statement { command, span })
        .collect();
    Ok(Command::Repeat { count, body })
}

/// A live flight gesture. Translation is optional so right-mouse steering
/// without W can turn in place.
///
/// The emitted program is a sequence of whole sample windows. A window is only
/// written once it is fully in the past, so a rotation that arrives later can
/// never be written into an earlier part of the flight.
#[derive(Clone, Debug)]
pub struct Gesture {
    start: Pose,
    pose: Pose,
    direction: Option<Direction>,
    elapsed: f32,
    /// End of the last written segment, in scene seconds.
    emitted_time: f32,
    pending_yaw: f32,
    pending_pitch: f32,
    /// Sample boundary at which the pending rotation is written.
    pending_rotation_time: f32,
    steered: bool,
    emitted: Vec<Command>,
}

impl Gesture {
    pub fn new(pose: Pose, direction: Option<Direction>) -> Self {
        Self {
            start: pose,
            pose,
            direction,
            elapsed: 0.0,
            emitted_time: 0.0,
            pending_yaw: 0.0,
            pending_pitch: 0.0,
            pending_rotation_time: 0.0,
            steered: false,
            emitted: Vec::new(),
        }
    }

    pub fn start_pose(&self) -> Pose {
        self.start
    }

    pub fn pose(&self) -> Pose {
        self.pose
    }

    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    pub fn direction(&self) -> Option<Direction> {
        self.direction
    }

    pub fn has_steering(&self) -> bool {
        self.steered
    }

    /// Sample boundary at or after `time`. Exact multiples stay on the grid, so
    /// frame splitting never shifts a window.
    fn boundary_at_or_after(time: f32) -> f32 {
        if !time.is_finite() || time <= 0.0 {
            return 0.0;
        }
        ((time / SAMPLE_SECONDS) - 1e-4).ceil() * SAMPLE_SECONDS
    }

    /// Starts translating with `direction` from the current pose. Windows that
    /// were flown without a direction are written before the change, so their
    /// time never turns into distance.
    pub fn set_direction(&mut self, direction: Direction) {
        if self.direction.is_some() {
            return;
        }
        self.flush();
        // Close the partially flown window with the heading that was actually
        // used, so waiting and steering before W never turn into distance.
        if self.elapsed - self.emitted_time > 1e-5 {
            self.emit_until(self.elapsed);
        }
        self.direction = Some(direction);
    }

    /// Rotates the live pose and schedules the rotation for the next sample
    /// boundary. `yaw` turns about world Z, `pitch` raises the nose.
    pub fn turn(&mut self, yaw: f32, pitch: f32) {
        self.schedule_rotation(self.elapsed, yaw, pitch);
    }

    /// Applies a rotation to the live pose and writes it at the first sample
    /// boundary at or after `at_time`.
    fn schedule_rotation(&mut self, at_time: f32, yaw: f32, pitch: f32) {
        if !yaw.is_finite() || !pitch.is_finite() || (yaw == 0.0 && pitch == 0.0) {
            return;
        }
        if self.pending_yaw == 0.0 && self.pending_pitch == 0.0 {
            self.pending_rotation_time = Self::boundary_at_or_after(at_time);
        }
        self.steered = true;
        self.pending_yaw += yaw;
        self.pending_pitch += pitch;
        self.pose = self.pose.yawed(yaw).pitched(pitch);
    }

    /// Advances by a monotonic time delta. `mouse` is the relative steer delta
    /// since the previous call; pulling the mouse down raises the nose.
    pub fn advance(&mut self, dt: f32, mouse: Vec2) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        // The frame's steering is applied at the start of its samples: the frame
        // in which the input arrived is the earliest one it can belong to, and
        // the frames before it keep the heading that was actually flown.
        self.schedule_rotation(
            self.elapsed,
            -mouse.x * MOUSE_DEGREES_PER_PIXEL,
            mouse.y * MOUSE_DEGREES_PER_PIXEL,
        );
        if let Some(direction) = self.direction {
            self.pose = self.pose.moved(direction, FLIGHT_SPEED * dt);
        }
        self.elapsed += dt;
        self.flush();
    }

    /// Writes every sample window that is fully in the past.
    fn flush(&mut self) {
        loop {
            let boundary = self.next_boundary();
            if boundary > self.elapsed + 1e-5 {
                break;
            }
            self.emit_until(boundary);
        }
    }

    /// Next sample boundary strictly after the last written segment.
    fn next_boundary(&self) -> f32 {
        let index = (self.emitted_time / SAMPLE_SECONDS + 1e-4).floor() + 1.0;
        index * SAMPLE_SECONDS
    }

    /// Writes one segment `[emitted_time, end)`. A rotation is written at the
    /// start of the segment only once its time has been reached, so it can
    /// never be placed before the flight that already happened.
    fn emit_until(&mut self, end: f32) {
        let start = self.emitted_time;
        if end <= start + 1e-6 {
            return;
        }
        if self.pending_rotation_time <= start + 1e-5
            && (self.pending_yaw != 0.0 || self.pending_pitch != 0.0)
        {
            let yaw = std::mem::take(&mut self.pending_yaw);
            let pitch = std::mem::take(&mut self.pending_pitch);
            if yaw.abs() > 1e-5 {
                self.emitted.push(Command::Yaw { degrees: yaw });
            }
            if pitch.abs() > 1e-5 {
                self.emitted.push(Command::Pitch { degrees: pitch });
            }
        }
        if let Some(direction) = self.direction {
            let duration = end - start;
            self.emitted.push(Command::Move {
                direction,
                distance: FLIGHT_SPEED * duration,
                duration,
            });
        }
        self.emitted_time = end;
    }

    /// The whole gesture so far, including the open window, for a live preview.
    /// Nothing is added to the document.
    pub fn snapshot(&self) -> Vec<Command> {
        let mut commands = self.emitted.clone();
        if self.pending_yaw.abs() > 1e-5 {
            commands.push(Command::Yaw {
                degrees: self.pending_yaw,
            });
        }
        if self.pending_pitch.abs() > 1e-5 {
            commands.push(Command::Pitch {
                degrees: self.pending_pitch,
            });
        }
        let partial = self.elapsed - self.emitted_time;
        if let Some(direction) = self.direction {
            if partial > 1e-5 {
                commands.push(Command::Move {
                    direction,
                    distance: FLIGHT_SPEED * partial,
                    duration: partial,
                });
            }
        }
        commands
    }

    /// Finishes the gesture. A straight press-and-hold collapses to one
    /// movement command, so a two second hold is `FORWARD 2 OVER 2`.
    pub fn finish(mut self) -> Vec<Command> {
        if !self.steered {
            // The sampled windows of a straight hold collapse to one movement,
            // so a two second press is `FORWARD 2 OVER 2`, not twenty slices.
            let mut commands = Vec::new();
            if let Some(direction) = self.direction {
                if self.elapsed > 1e-5 {
                    commands.push(Command::Move {
                        direction,
                        distance: FLIGHT_SPEED * self.elapsed,
                        duration: self.elapsed,
                    });
                }
            }
            return commands;
        }
        self.flush();
        let remaining = self.elapsed - self.emitted_time;
        if let Some(direction) = self.direction {
            if remaining > 1e-5 {
                self.emitted.push(Command::Move {
                    direction,
                    distance: FLIGHT_SPEED * remaining,
                    duration: remaining,
                });
            }
        }
        if self.pending_yaw.abs() > 1e-5 {
            let yaw = std::mem::take(&mut self.pending_yaw);
            self.emitted.push(Command::Yaw { degrees: yaw });
        }
        if self.pending_pitch.abs() > 1e-5 {
            let pitch = std::mem::take(&mut self.pending_pitch);
            self.emitted.push(Command::Pitch { degrees: pitch });
        }
        self.emitted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_straight_two_second_hold_is_one_movement_command() {
        let mut gesture = Gesture::new(Pose::default(), Some(Direction::Forward));
        for _ in 0..20 {
            gesture.advance(0.1, Vec2::ZERO);
        }
        let commands = gesture.finish();

        assert_eq!(commands.len(), 1);
        match commands[0] {
            Command::Move {
                direction,
                distance,
                duration,
            } => {
                assert_eq!(direction, Direction::Forward);
                assert!((distance - 2.0).abs() < 1e-4);
                assert!((duration - 2.0).abs() < 1e-4);
            }
            ref other => panic!("expected movement, got {other:?}"),
        }
    }

    #[test]
    fn steering_is_sampled_and_mouse_vertical_is_inverted() {
        let mut gesture = Gesture::new(Pose::default(), Some(Direction::Forward));
        for _ in 0..10 {
            gesture.advance(0.1, Vec2::new(0.0, 10.0));
        }
        let final_heading = gesture.pose().heading;
        let commands = gesture.finish();

        let pitches: Vec<f32> = commands
            .iter()
            .filter_map(|command| match command {
                Command::Pitch { degrees } => Some(*degrees),
                _ => None,
            })
            .collect();
        assert!(!pitches.is_empty());
        assert!(pitches.iter().all(|degrees| *degrees > 0.0));
        assert!(final_heading.z > 0.0);
    }

    #[test]
    fn repeat_blocks_reject_empty_patterns_and_invalid_counts() {
        assert!(repeat_block(2, Vec::new()).is_err());
        assert!(repeat_block(0, vec![move_tap(Direction::Forward)]).is_err());
        assert!(repeat_block(1, vec![move_tap(Direction::Forward)]).is_ok());
    }

    #[test]
    fn earlier_material_events_become_negative_offsets() {
        match material_event(EventMode::Before, 1.5, TargetKind::Point, "origin", "pink") {
            Command::Event {
                timing, seconds, ..
            } => {
                assert_eq!(timing, EventTiming::Offset);
                assert!((seconds + 1.5).abs() < 1e-6);
            }
            other => panic!("expected event, got {other:?}"),
        }
    }
}
