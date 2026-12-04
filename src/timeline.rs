use crate::dsl::{
    self, Command, Diagnostic, Direction, EventTiming, Program, SourceSpan, Statement, MAX_GEOMETRY,
};
use glam::{Quat, Vec3};
use std::collections::HashMap;

pub use crate::dsl::TargetKind;

/// Drawing pose of the Wisp: position plus the orientation used by `FORWARD`.
/// The compiler and the live first-person flight use this one model, so a
/// gesture and its replay cannot drift apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: Vec3,
    pub heading: Vec3,
    pub right: Vec3,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            heading: Vec3::Y,
            right: Vec3::X,
        }
    }
}

impl Pose {
    /// `YAW` rotates about world Z, so it turns the heading without tilting it.
    pub fn yawed(self, degrees: f32) -> Self {
        if !degrees.is_finite() || degrees == 0.0 {
            return self;
        }
        let rotation = Quat::from_rotation_z(degrees.to_radians());
        Self {
            position: self.position,
            heading: (rotation * self.heading).normalize(),
            right: (rotation * self.right).normalize(),
        }
    }

    /// `PITCH` rotates about the current right axis. It is intentionally not
    /// clamped, so a full vertical loop is reachable.
    pub fn pitched(self, degrees: f32) -> Self {
        if !degrees.is_finite() || degrees == 0.0 {
            return self;
        }
        let rotation = Quat::from_axis_angle(self.right, degrees.to_radians());
        Self {
            position: self.position,
            heading: (rotation * self.heading).normalize(),
            right: self.right,
        }
    }

    /// `UP`/`DOWN` always follow world Z, even when the Wisp is upside down.
    pub fn moved(self, direction: Direction, distance: f32) -> Self {
        let step = match direction {
            Direction::Forward => self.heading,
            Direction::Up => Vec3::Z,
            Direction::Down => -Vec3::Z,
        };
        Self {
            position: self.position + step * distance,
            ..self
        }
    }
}

#[derive(Clone, Debug)]
pub struct Movement {
    pub start: f32,
    pub end: f32,
    pub from: Vec3,
    pub to: Vec3,
    pub span: SourceSpan,
}

#[derive(Clone, Debug)]
pub struct StrokeVertex {
    pub position: Vec3,
    pub birth: f32,
    pub segment_start: f32,
    pub stroke_u: f32,
}

#[derive(Clone, Debug)]
pub struct Stroke {
    pub name: String,
    pub layer: String,
    pub material: String,
    pub order: usize,
    /// `0` for the main program, otherwise the placement that created it.
    pub scope: u32,
    pub vertices: Vec<StrokeVertex>,
}

#[derive(Clone, Debug)]
pub struct Point {
    pub name: String,
    pub layer: String,
    pub material: String,
    pub position: Vec3,
    pub birth: f32,
    /// Position of the creating command in expanded source order. At equal
    /// scene times an object only exists for events that come later.
    pub order: usize,
    /// `0` for the main program, otherwise the placement that created it.
    pub scope: u32,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub time: f32,
    pub kind: TargetKind,
    pub name: String,
    pub material: String,
    pub order: usize,
    pub span: SourceSpan,
    /// Events only ever reach objects created by the same placement.
    pub scope: u32,
}

/// Where one compiled flight came from: the effect definition and the index of
/// the placement that instanced it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlightPlacement {
    pub effect: String,
    pub index: usize,
}

#[derive(Clone, Debug)]
struct Layer {
    name: String,
    birth: f32,
    order: usize,
}

/// Resolved timing of one expanded source statement, exposed to the tile
/// inspector so the UI never recomputes timing on its own.
#[derive(Clone, Debug)]
pub struct StatementTiming {
    pub span: SourceSpan,
    pub order: usize,
    /// Drawing cursor before the command.
    pub cursor_before: f32,
    /// Drawing cursor after the command.
    pub cursor_after: f32,
    /// Resolved scene time of an AT/OFFSET event.
    pub event_time: Option<f32>,
}

impl StatementTiming {
    pub fn is_event(&self) -> bool {
        self.event_time.is_some()
    }
}

#[derive(Clone, Debug)]
enum PositionAction {
    Move(Movement),
    Goto { time: f32, position: Vec3 },
}

#[derive(Clone, Debug)]
struct PoseSample {
    time: f32,
    pose: Pose,
}

/// One `FLIGHT` block with its own global range, drawing cursor and pose. Its
/// commands live on the shared scene clock, but its cursor never advances the
/// main program.
#[derive(Clone, Debug)]
pub struct FlightInfo {
    pub name: String,
    /// Unique row identity: the flight name for the main program, and
    /// `effect#placement/flight` for a flight instanced by a placement.
    pub key: String,
    /// `None` for a flight written directly in the program.
    pub placement: Option<FlightPlacement>,
    pub layer: String,
    pub start: f32,
    pub end: f32,
    pub span: SourceSpan,
    initial: Pose,
    poses: Vec<PoseSample>,
    positions: Vec<PositionAction>,
}

impl FlightInfo {
    /// Pose of this flight alone at a global scene time. Before its start the
    /// flight is still on its start pose; after its end it holds the final one.
    pub fn pose_at(&self, time: f32) -> Pose {
        let time = if time.is_finite() { time.max(0.0) } else { 0.0 };
        let mut pose = self.initial;
        for sample in &self.poses {
            if sample.time <= time {
                pose = sample.pose;
            } else {
                break;
            }
        }
        Pose {
            position: interpolate_position(&self.positions, self.initial.position, time),
            ..pose
        }
    }
}

#[derive(Clone, Debug)]
pub struct Timeline {
    end: f32,
    main_poses: Vec<PoseSample>,
    points: Vec<Point>,
    strokes: Vec<Stroke>,
    movements: Vec<Movement>,
    main_movements: Vec<Movement>,
    main_positions: Vec<PositionAction>,
    events: Vec<Event>,
    boundaries: Vec<f32>,
    layers: Vec<Layer>,
    timings: Vec<StatementTiming>,
    flights: Vec<FlightInfo>,
}

impl Timeline {
    pub fn scene_end(&self) -> f32 {
        self.end
    }

    /// Drawing pose of the main program at a scene time. Orientation comes from
    /// the last rotation command at or before the time; position is
    /// interpolated through the active movement exactly as the rendered Wisp
    /// is. Flights never change this pose.
    pub fn pose_at(&self, time: f32) -> Pose {
        let time = if time.is_finite() { time.max(0.0) } else { 0.0 };
        let mut pose = Pose::default();
        for sample in &self.main_poses {
            if sample.time <= time {
                pose = sample.pose;
            } else {
                break;
            }
        }
        Pose {
            position: interpolate_position(&self.main_positions, Vec3::ZERO, time),
            ..pose
        }
    }

    /// Program cursor time of the last drawing command, used as the default
    /// absolute time for a new `AT` event.
    pub fn end_pose_time(&self) -> f32 {
        self.main_poses
            .last()
            .map(|sample| sample.time)
            .unwrap_or(0.0)
    }

    /// Pose after every command: the end of the program's drawing, ignoring
    /// later absolute `AT` events.
    pub fn end_pose(&self) -> Pose {
        self.main_poses
            .last()
            .map(|sample| sample.pose)
            .unwrap_or_default()
    }

    pub fn flights(&self) -> &[FlightInfo] {
        &self.flights
    }

    pub fn flight(&self, name: &str) -> Option<&FlightInfo> {
        self.flights.iter().find(|flight| flight.name == name)
    }

    pub fn flight_by_key(&self, key: &str) -> Option<&FlightInfo> {
        self.flights.iter().find(|flight| flight.key == key)
    }

    /// Pose of one named flight at a global time, or `None` if it is unknown.
    pub fn flight_pose_at(&self, name: &str, time: f32) -> Option<Pose> {
        self.flight(name).map(|flight| flight.pose_at(time))
    }

    pub fn movements(&self) -> &[Movement] {
        &self.movements
    }

    pub fn events(&self) -> &[Event] {
        &self.events
    }

    pub fn boundaries(&self) -> &[f32] {
        &self.boundaries
    }

    pub fn points(&self) -> &[Point] {
        &self.points
    }

    pub fn strokes(&self) -> &[Stroke] {
        &self.strokes
    }

    pub fn layer_names(&self) -> impl Iterator<Item = &str> {
        self.layers.iter().map(|layer| layer.name.as_str())
    }

    /// Resolved timings of every expansion of the statement at `span`.
    pub fn timings_for_span(&self, span: SourceSpan) -> Vec<&StatementTiming> {
        self.timings
            .iter()
            .filter(|timing| timing.span == span)
            .collect()
    }

    /// The movement command registered for the statement at `span`.
    pub fn movement_for_span(&self, span: SourceSpan) -> Option<&Movement> {
        self.movements.iter().find(|movement| movement.span == span)
    }

    /// Scene times of the events produced by the statement at `span`.
    pub fn event_times_for_span(&self, span: SourceSpan) -> Vec<f32> {
        self.events
            .iter()
            .filter(|event| event.span == span)
            .map(|event| event.time)
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct SceneState {
    pub wisp: Vec3,
    pub points: Vec<Point>,
    pub strokes: Vec<Stroke>,
    pub active_movement: Option<Movement>,
}

impl SceneState {
    pub fn point_material(&self, name: &str) -> &str {
        self.points
            .iter()
            .find(|point| point.name == name)
            .map(|point| point.material.as_str())
            .unwrap_or("")
    }

    pub fn stroke_material(&self, name: &str) -> &str {
        self.strokes
            .iter()
            .find(|stroke| stroke.name == name)
            .map(|stroke| stroke.material.as_str())
            .unwrap_or("")
    }
}

/// Rigid placement applied while one effect placement compiles: translate by
/// `offset`, rotate about world Z and shift absolute event times by
/// `time_offset`. `scope` keeps its objects apart from every other placement.
#[derive(Clone, Debug)]
struct PlacementTransform {
    offset: Vec3,
    rotation: Quat,
    time_offset: f32,
    effect: String,
    index: usize,
}

struct Compiler {
    position: Vec3,
    heading: Vec3,
    right: Vec3,
    cursor: f32,
    active_layer: String,
    active_stroke: Option<usize>,
    active_stroke_span: Option<SourceSpan>,
    points: Vec<Point>,
    strokes: Vec<Stroke>,
    movements: Vec<Movement>,
    main_movements: Vec<Movement>,
    /// Position actions of the pose currently being compiled. A flight swaps
    /// its own list in, so it can never move the main program.
    position_actions: Vec<PositionAction>,
    events: Vec<Event>,
    boundaries: Vec<f32>,
    layers: Vec<Layer>,
    timings: Vec<StatementTiming>,
    poses: Vec<PoseSample>,
    expanded_order: usize,
    geometry_vertices: usize,
    flight_depth: usize,
    flights: Vec<FlightInfo>,
    effects: HashMap<String, Vec<Statement>>,
    placement_counts: HashMap<String, usize>,
    active_placement: Option<PlacementTransform>,
    /// Scope of the objects being compiled right now; `0` is the main program.
    scope: u32,
    next_scope: u32,
}

impl Compiler {
    fn new() -> Self {
        Self {
            position: Vec3::ZERO,
            heading: Vec3::Y,
            right: Vec3::X,
            cursor: 0.0,
            active_layer: "default".to_string(),
            active_stroke: None,
            active_stroke_span: None,
            points: Vec::new(),
            strokes: Vec::new(),
            movements: Vec::new(),
            main_movements: Vec::new(),
            position_actions: Vec::new(),
            events: Vec::new(),
            boundaries: vec![0.0],
            layers: vec![Layer {
                name: "default".to_string(),
                birth: 0.0,
                order: 0,
            }],
            timings: Vec::new(),
            poses: vec![PoseSample {
                time: 0.0,
                pose: Pose::default(),
            }],
            expanded_order: 0,
            geometry_vertices: 0,
            flight_depth: 0,
            flights: Vec::new(),
            effects: HashMap::new(),
            placement_counts: HashMap::new(),
            active_placement: None,
            scope: 0,
            next_scope: 1,
        }
    }

    /// Definitions are collected first so a `PLACE` may appear before them.
    fn collect_effects(&mut self, statements: &[Statement]) {
        for statement in statements {
            if let Command::Effect { name, body } = &statement.command {
                self.effects.insert(name.clone(), body.clone());
            }
        }
    }

    fn diagnostic(&self, span: SourceSpan, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            message: message.into(),
            span,
        }
    }

    fn compile_statements(&mut self, statements: &[dsl::Statement]) -> Result<(), Diagnostic> {
        for statement in statements {
            let cursor_before = self.cursor;
            self.expanded_order += 1;
            let statement_order = self.expanded_order;
            let mut event_time = None;
            match &statement.command {
                Command::Repeat { count, body } => {
                    for _ in 0..*count {
                        self.compile_statements(body)?;
                    }
                }
                Command::Pose { .. } => {
                    return Err(self.diagnostic(
                        statement.span,
                        "POSE is only allowed as the first command inside FLIGHT",
                    ));
                }
                Command::Flight {
                    name,
                    start,
                    layer,
                    body,
                } => {
                    self.compile_flight(name, name, *start, layer, body, statement.span)?;
                }
                Command::Effect { .. } => {}
                Command::Place {
                    effect,
                    start,
                    position,
                    rotation,
                } => {
                    self.compile_placement(effect, *start, position, *rotation, statement.span)?;
                }
                Command::Layer { name } => {
                    self.active_layer.clone_from(name);
                    if !self.layers.iter().any(|layer| layer.name == *name) {
                        self.layers.push(Layer {
                            name: name.clone(),
                            birth: self.cursor,
                            order: statement_order,
                        });
                    }
                    self.boundaries.push(self.cursor);
                }
                Command::Goto { x, y, z } => {
                    if self.active_stroke.is_some() {
                        return Err(self.diagnostic(
                            statement.span,
                            "GOTO is not allowed inside an open stroke",
                        ));
                    }
                    let target = Vec3::new(*x, *y, *z);
                    self.position = match &self.active_placement {
                        Some(transform) => transform.offset + transform.rotation * target,
                        None => target,
                    };
                    self.position_actions.push(PositionAction::Goto {
                        time: self.cursor,
                        position: self.position,
                    });
                    self.boundaries.push(self.cursor);
                }
                Command::Point { name, material } => {
                    self.points.push(Point {
                        name: name.clone(),
                        layer: self.active_layer.clone(),
                        material: material.clone(),
                        position: self.position,
                        birth: self.cursor,
                        order: statement_order,
                        scope: self.scope,
                    });
                    self.geometry_vertices = self.geometry_vertices.saturating_add(1);
                    self.boundaries.push(self.cursor);
                }
                Command::BeginStroke { name, material } => {
                    if self.active_stroke.is_some() {
                        return Err(
                            self.diagnostic(statement.span, "BEGIN_STROKE cannot be nested")
                        );
                    }
                    self.strokes.push(Stroke {
                        name: name.clone(),
                        layer: self.active_layer.clone(),
                        material: material.clone(),
                        order: statement_order,
                        scope: self.scope,
                        vertices: vec![StrokeVertex {
                            position: self.position,
                            birth: self.cursor,
                            segment_start: self.cursor,
                            stroke_u: 0.0,
                        }],
                    });
                    self.active_stroke = Some(self.strokes.len() - 1);
                    self.active_stroke_span = Some(statement.span);
                    self.geometry_vertices = self.geometry_vertices.saturating_add(1);
                    self.boundaries.push(self.cursor);
                }
                Command::EndStroke => {
                    if self.active_stroke.take().is_none() {
                        return Err(self.diagnostic(
                            statement.span,
                            "END_STROKE has no matching BEGIN_STROKE",
                        ));
                    }
                    self.active_stroke_span = None;
                    self.boundaries.push(self.cursor);
                }
                Command::Move {
                    direction,
                    distance,
                    duration,
                } => {
                    let start_time = self.cursor;
                    let end_time = start_time + duration;
                    if !end_time.is_finite() {
                        return Err(
                            self.diagnostic(statement.span, "Movement end time is not finite")
                        );
                    }
                    let from = self.position;
                    let direction = match direction {
                        Direction::Forward => self.heading,
                        Direction::Up => Vec3::Z,
                        Direction::Down => -Vec3::Z,
                    };
                    let to = from + direction * distance;
                    if !to.is_finite() {
                        return Err(self.diagnostic(
                            statement.span,
                            "Movement produced non-finite coordinates",
                        ));
                    }
                    let movement = Movement {
                        start: start_time,
                        end: end_time,
                        from,
                        to,
                        span: statement.span,
                    };
                    self.movements.push(movement.clone());
                    if self.flight_depth == 0 {
                        self.main_movements.push(movement.clone());
                    }
                    self.position_actions.push(PositionAction::Move(movement));
                    if let Some(stroke_index) = self.active_stroke {
                        self.strokes[stroke_index].vertices.push(StrokeVertex {
                            position: to,
                            birth: end_time,
                            segment_start: start_time,
                            stroke_u: 0.0,
                        });
                        let samples = ((*duration * 20.0).ceil() as usize).clamp(1, 400);
                        self.geometry_vertices = self.geometry_vertices.saturating_add(samples);
                    }
                    self.position = to;
                    self.cursor = end_time;
                    self.boundaries.push(start_time);
                    self.boundaries.push(end_time);
                }
                Command::Yaw { degrees } => {
                    let rotation = Quat::from_rotation_z(degrees.to_radians());
                    self.heading = (rotation * self.heading).normalize();
                    self.right = (rotation * self.right).normalize();
                    self.boundaries.push(self.cursor);
                }
                Command::Pitch { degrees } => {
                    let rotation = Quat::from_axis_angle(self.right, degrees.to_radians());
                    self.heading = (rotation * self.heading).normalize();
                    self.boundaries.push(self.cursor);
                }
                Command::Wait { seconds } => {
                    let end_time = self.cursor + seconds;
                    if !end_time.is_finite() {
                        return Err(self.diagnostic(statement.span, "Wait end time is not finite"));
                    }
                    self.cursor = end_time;
                    self.boundaries.push(self.cursor);
                }
                Command::Event {
                    timing,
                    seconds,
                    target,
                    name,
                    material,
                } => {
                    // Inside an effect the written time is relative to the
                    // effect's own zero, so every placement keeps the timing.
                    let time = match timing {
                        EventTiming::At => {
                            *seconds
                                + self
                                    .active_placement
                                    .as_ref()
                                    .map_or(0.0, |transform| transform.time_offset)
                        }
                        EventTiming::Offset => self.cursor + seconds,
                    };
                    if !time.is_finite() || time < 0.0 {
                        return Err(self.diagnostic(
                            statement.span,
                            "Event time must be finite and at or after zero",
                        ));
                    }
                    event_time = Some(time);
                    self.events.push(Event {
                        time,
                        kind: *target,
                        name: name.clone(),
                        material: material.clone(),
                        order: self.expanded_order,
                        span: statement.span,
                        scope: self.scope,
                    });
                    self.boundaries.push(time);
                }
            }

            if self.geometry_vertices > MAX_GEOMETRY {
                return Err(self.diagnostic(
                    statement.span,
                    format!("geometry limit of {MAX_GEOMETRY} vertices exceeded"),
                ));
            }

            self.timings.push(StatementTiming {
                span: statement.span,
                order: statement_order,
                cursor_before,
                cursor_after: self.cursor,
                event_time,
            });
            self.poses.push(PoseSample {
                time: self.cursor,
                pose: Pose {
                    position: self.position,
                    heading: self.heading,
                    right: self.right,
                },
            });
        }
        Ok(())
    }

    /// Instances one effect: every flight inside it is compiled with the
    /// placement's transform, its own scope and the placement's start time.
    fn compile_placement(
        &mut self,
        effect: &str,
        start: f32,
        position: &[f32; 3],
        rotation: f32,
        span: SourceSpan,
    ) -> Result<(), Diagnostic> {
        let Some(body) = self.effects.get(effect).cloned() else {
            return Err(
                self.diagnostic(span, format!("PLACE refers to undefined EFFECT `{effect}`"))
            );
        };
        let index = {
            let count = self.placement_counts.entry(effect.to_string()).or_insert(0);
            let index = *count;
            *count += 1;
            index
        };
        let outer_scope = self.scope;
        self.scope = self.next_scope;
        self.next_scope += 1;
        let outer = self.active_placement.replace(PlacementTransform {
            offset: Vec3::from_array(*position),
            rotation: Quat::from_rotation_z(rotation.to_radians()),
            time_offset: start,
            effect: effect.to_string(),
            index,
        });
        let mut result = Ok(());
        for statement in &body {
            let Command::Flight {
                name,
                start: relative,
                layer,
                body: flight_body,
            } = &statement.command
            else {
                continue;
            };
            let key = format!("{effect}#{index}/{name}");
            result = self.compile_flight(
                name,
                &key,
                start + relative,
                layer,
                flight_body,
                statement.span,
            );
            if result.is_err() {
                break;
            }
        }
        self.active_placement = outer;
        self.scope = outer_scope;
        result
    }

    /// Compiles one `FLIGHT` body with its own cursor, pose and layer. The
    /// main program's state is restored untouched afterwards.
    fn compile_flight(
        &mut self,
        name: &str,
        key: &str,
        start: f32,
        layer: &str,
        body: &[dsl::Statement],
        span: SourceSpan,
    ) -> Result<(), Diagnostic> {
        let Some(dsl::Statement {
            command:
                Command::Pose {
                    x,
                    y,
                    z,
                    heading,
                    right,
                },
            ..
        }) = body.first()
        else {
            return Err(self.diagnostic(span, "FLIGHT must start with a POSE line"));
        };
        let mut heading = normalize_axis(*heading, Vec3::Y);
        let mut right = normalize_axis(*right, Vec3::X);
        let mut position = Vec3::new(*x, *y, *z);
        if let Some(transform) = &self.active_placement {
            position = transform.offset + transform.rotation * position;
            heading = (transform.rotation * heading).normalize();
            right = (transform.rotation * right).normalize();
        }
        let initial = Pose {
            position,
            heading,
            right,
        };
        if !start.is_finite() || start < 0.0 {
            return Err(self.diagnostic(
                span,
                "FLIGHT start time must be finite and at or after zero",
            ));
        }
        if !self.layers.iter().any(|existing| existing.name == layer) {
            self.layers.push(Layer {
                name: layer.to_string(),
                birth: start,
                order: self.expanded_order,
            });
        }

        let saved = (
            self.position,
            self.heading,
            self.right,
            self.cursor,
            std::mem::take(&mut self.active_layer),
            self.active_stroke,
            self.active_stroke_span,
        );
        let saved_positions = std::mem::take(&mut self.position_actions);
        let saved_poses = std::mem::take(&mut self.poses);

        self.position = initial.position;
        self.heading = initial.heading;
        self.right = initial.right;
        self.cursor = start;
        self.active_layer = layer.to_string();
        self.active_stroke = None;
        self.active_stroke_span = None;
        self.poses.push(PoseSample {
            time: start,
            pose: initial,
        });
        self.boundaries.push(start);
        self.flight_depth += 1;
        let result = self.compile_statements(&body[1..]);
        self.flight_depth -= 1;

        let open_stroke = self.active_stroke_span;
        let end = self.cursor;
        let positions = std::mem::replace(&mut self.position_actions, saved_positions);
        let poses = std::mem::replace(&mut self.poses, saved_poses);
        (
            self.position,
            self.heading,
            self.right,
            self.cursor,
            self.active_layer,
            self.active_stroke,
            self.active_stroke_span,
        ) = saved;
        result?;
        if let Some(stroke_span) = open_stroke {
            return Err(Diagnostic {
                message: format!("FLIGHT `{name}` ends with an open stroke"),
                span: stroke_span,
            });
        }
        self.flights.push(FlightInfo {
            name: name.to_string(),
            key: key.to_string(),
            placement: self
                .active_placement
                .as_ref()
                .map(|transform| FlightPlacement {
                    effect: transform.effect.clone(),
                    index: transform.index,
                }),
            layer: layer.to_string(),
            start,
            end,
            span,
            initial,
            poses,
            positions,
        });
        Ok(())
    }

    fn validate_events(&self) -> Result<(), Diagnostic> {
        for event in &self.events {
            let target = match event.kind {
                TargetKind::Point => self
                    .points
                    .iter()
                    .find(|point| point.name == event.name && point.scope == event.scope)
                    .map(|point| (point.birth, point.order)),
                TargetKind::Stroke => self
                    .strokes
                    .iter()
                    .find(|stroke| stroke.name == event.name && stroke.scope == event.scope)
                    .map(|stroke| {
                        (
                            stroke.vertices.first().map_or(0.0, |vertex| vertex.birth),
                            stroke.order,
                        )
                    }),
                TargetKind::Layer => self
                    .layers
                    .iter()
                    .find(|layer| layer.name == event.name)
                    .map(|layer| (layer.birth, layer.order)),
            };
            let Some((birth, creation_order)) = target else {
                return Err(Diagnostic {
                    message: format!(
                        "event target {:?} `{}` does not exist",
                        event.kind, event.name
                    ),
                    span: event.span,
                });
            };
            if event.time < birth {
                return Err(Diagnostic {
                    message: format!("event target `{}` is created after event time", event.name),
                    span: event.span,
                });
            }
            if event.time == birth && creation_order > event.order {
                return Err(Diagnostic {
                    message: format!(
                        "event target `{}` is created at the same time but after the event; move the creating command before the event",
                        event.name
                    ),
                    span: event.span,
                });
            }
        }
        Ok(())
    }
}

fn normalize_stroke(stroke: &mut Stroke) {
    let total_length = stroke
        .vertices
        .windows(2)
        .map(|pair| pair[0].position.distance(pair[1].position))
        .sum::<f32>();
    let mut cumulative = 0.0;
    for index in 0..stroke.vertices.len() {
        if index > 0 {
            cumulative += stroke.vertices[index - 1]
                .position
                .distance(stroke.vertices[index].position);
        }
        stroke.vertices[index].stroke_u = if total_length > 0.0 {
            cumulative / total_length
        } else {
            0.0
        };
    }
}

pub fn compile(program: &Program) -> Result<Timeline, Vec<Diagnostic>> {
    let mut compiler = Compiler::new();
    compiler.collect_effects(&program.statements);
    compiler
        .compile_statements(&program.statements)
        .map_err(|error| vec![error])?;
    if let Some(span) = compiler.active_stroke_span {
        return Err(vec![Diagnostic {
            message: "Program ends with an open stroke".to_string(),
            span,
        }]);
    }
    compiler.validate_events().map_err(|error| vec![error])?;
    for stroke in &mut compiler.strokes {
        normalize_stroke(stroke);
    }
    compiler.events.sort_by(|left, right| {
        left.time
            .total_cmp(&right.time)
            .then(left.order.cmp(&right.order))
    });
    let latest_event = compiler
        .events
        .iter()
        .map(|event| event.time)
        .fold(0.0f32, f32::max);
    let latest_flight = compiler
        .flights
        .iter()
        .map(|flight| flight.end)
        .fold(0.0f32, f32::max);
    let end = compiler.cursor.max(latest_event).max(latest_flight);
    compiler.boundaries.push(end);
    compiler.boundaries.sort_by(f32::total_cmp);
    compiler.boundaries.dedup_by(|left, right| *left == *right);

    Ok(Timeline {
        end,
        main_poses: compiler.poses,
        points: compiler.points,
        strokes: compiler.strokes,
        movements: compiler.movements,
        main_movements: compiler.main_movements,
        main_positions: compiler.position_actions,
        events: compiler.events,
        boundaries: compiler.boundaries,
        layers: compiler.layers,
        timings: compiler.timings,
        flights: compiler.flights,
    })
}

pub fn compile_source(source: &str) -> Result<Timeline, String> {
    let program = dsl::parse(source).map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .map(|diagnostic| diagnostic.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    compile(&program).map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .map(|error| error.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    })
}

/// Czech explanation for a compile failure caused by an event that would run
/// before its target exists. The compiler keeps its own English message for
/// tile diagnostics; the editor shows this text when a rejected edit is
/// otherwise only a wall of compiler output.
pub fn explain_event_order_error(message: &str) -> Option<String> {
    // Compiled messages carry a `line:column:` prefix, so the marker is searched
    // for rather than anchored.
    let start = message.find("event target ")?;
    let rest = &message[start..];
    let name = rest.split('`').nth(1).unwrap_or("?");
    if rest.contains("does not exist") {
        return Some(format!(
            "Změna odmítnuta: událost pro `{name}` by mířila na cíl, který v novém čase neexistuje."
        ));
    }
    if rest.contains("is created after event time")
        || rest.contains("is created at the same time but after the event")
    {
        return Some(format!(
            "Změna odmítnuta: událost pro `{name}` by nastala dřív, než tento cíl vznikne."
        ));
    }
    None
}

/// At the same scene time an object exists for an event only when its creating
/// command comes before the event in expanded source order.
fn created_before_event(birth: f32, order: usize, event: &Event) -> bool {
    birth < event.time || (birth == event.time && order < event.order)
}

/// Normalizes a pose axis, falling back to `fallback` for a zero vector. The
/// parser rejects zero and parallel axes, so this only guards hand-built ones.
fn normalize_axis(axis: [f32; 3], fallback: Vec3) -> Vec3 {
    let vector = Vec3::from_array(axis);
    if vector.is_finite() && vector.length_squared() > 1e-10 {
        vector.normalize()
    } else {
        fallback
    }
}

fn interpolate_position(actions: &[PositionAction], initial: Vec3, time: f32) -> Vec3 {
    let mut position = initial;
    for action in actions {
        match action {
            PositionAction::Move(movement) => {
                if time < movement.start {
                    break;
                }
                if movement.end > movement.start && time < movement.end {
                    let amount = (time - movement.start) / (movement.end - movement.start);
                    return movement.from.lerp(movement.to, amount);
                }
                position = movement.to;
            }
            PositionAction::Goto {
                time: goto_time,
                position: goto_position,
            } => {
                if time < *goto_time {
                    break;
                }
                position = *goto_position;
            }
        }
    }
    position
}

fn visible_stroke(stroke: &Stroke, time: f32) -> Option<Stroke> {
    let first = stroke.vertices.first()?;
    if first.birth > time {
        return None;
    }
    let mut visible = vec![first.clone()];
    for pair in stroke.vertices.windows(2) {
        let next = &pair[1];
        if next.birth <= time {
            visible.push(next.clone());
        } else if time >= next.segment_start && next.birth > next.segment_start {
            let amount =
                ((time - next.segment_start) / (next.birth - next.segment_start)).clamp(0.0, 1.0);
            let last = visible.last().unwrap();
            visible.push(StrokeVertex {
                position: last.position.lerp(next.position, amount),
                birth: time,
                segment_start: next.segment_start,
                stroke_u: last.stroke_u + (next.stroke_u - last.stroke_u) * amount,
            });
        }
        if next.birth > time {
            break;
        }
    }
    Some(Stroke {
        name: stroke.name.clone(),
        layer: stroke.layer.clone(),
        material: stroke.material.clone(),
        order: stroke.order,
        scope: stroke.scope,
        vertices: visible,
    })
}

pub fn evaluate(timeline: &Timeline, scene_time: f32) -> SceneState {
    let time = if scene_time.is_finite() {
        scene_time.clamp(0.0, timeline.end)
    } else {
        0.0
    };
    let mut points = timeline
        .points
        .iter()
        .filter(|point| point.birth <= time)
        .cloned()
        .collect::<Vec<_>>();
    let mut strokes = timeline
        .strokes
        .iter()
        .filter_map(|stroke| visible_stroke(stroke, time))
        .collect::<Vec<_>>();

    for event in timeline.events.iter().filter(|event| event.time <= time) {
        // An event only reaches objects of the same placement, so one copy can
        // never recolour another copy's point or stroke.
        match event.kind {
            TargetKind::Point => {
                if let Some(point) = points.iter_mut().find(|point| {
                    point.name == event.name
                        && point.scope == event.scope
                        && created_before_event(point.birth, point.order, event)
                }) {
                    point.material.clone_from(&event.material);
                }
            }
            TargetKind::Stroke => {
                if let Some(stroke) = strokes.iter_mut().find(|stroke| {
                    stroke.name == event.name
                        && stroke.scope == event.scope
                        && stroke.vertices.first().is_some_and(|vertex| {
                            created_before_event(vertex.birth, stroke.order, event)
                        })
                }) {
                    stroke.material.clone_from(&event.material);
                }
            }
            TargetKind::Layer => {
                for point in points.iter_mut().filter(|point| {
                    point.layer == event.name
                        && point.scope == event.scope
                        && created_before_event(point.birth, point.order, event)
                }) {
                    point.material.clone_from(&event.material);
                }
                for stroke in strokes.iter_mut().filter(|stroke| {
                    stroke.layer == event.name
                        && stroke.scope == event.scope
                        && stroke.vertices.first().is_some_and(|vertex| {
                            created_before_event(vertex.birth, stroke.order, event)
                        })
                }) {
                    stroke.material.clone_from(&event.material);
                }
            }
        }
    }

    let active_movement = timeline
        .main_movements
        .iter()
        .find(|movement| time >= movement.start && time < movement.end)
        .cloned();

    SceneState {
        wisp: interpolate_position(&timeline.main_positions, Vec3::ZERO, time),
        points,
        strokes,
        active_movement,
    }
}
