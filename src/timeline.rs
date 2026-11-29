use crate::dsl::{self, MAX_EXPANSION, MAX_GEOMETRY, MAX_REPEAT};
use glam::Vec3;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct Movement {
    pub start: f32,
    pub end: f32,
    pub from: Vec3,
    pub to: Vec3,
}

#[derive(Clone, Debug)]
pub struct StrokeVertex {
    pub position: Vec3,
    pub birth: f32,
    pub stroke_u: f32,
}

#[derive(Clone, Debug)]
pub struct Stroke {
    pub name: String,
    pub layer: String,
    pub material: String,
    pub vertices: Vec<StrokeVertex>,
}

#[derive(Clone, Debug)]
pub struct Point {
    pub name: String,
    pub layer: String,
    pub material: String,
    pub position: Vec3,
    pub birth: f32,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub time: f32,
    pub kind: TargetKind,
    pub name: String,
    pub material: String,
    pub order: usize,
}

#[derive(Clone, Debug)]
pub enum TargetKind {
    Point,
    Stroke,
    Layer,
}

#[derive(Clone, Debug)]
pub struct Timeline {
    end: f32,
    initial_pos: Vec3,
    points: Vec<Point>,
    strokes: Vec<Stroke>,
    movements: Vec<Movement>,
    events: Vec<Event>,
    boundaries: Vec<f32>,
}

impl Timeline {
    pub fn scene_end(&self) -> f32 {
        self.end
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

fn strip_comment(line: &str) -> &str {
    let hash = line.find('#').unwrap_or(line.len());
    let slash = line.find("//").unwrap_or(line.len());
    &line[..hash.min(slash)].trim()
}

fn expand_repeat(lines: &[&str], index: &mut usize) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    while *index < lines.len() {
        let raw = strip_comment(lines[*index]);
        *index += 1;
        if raw.is_empty() {
            continue;
        }
        if raw.starts_with('}') {
            break;
        }
        if raw.starts_with("REPEAT ") {
            let rest = raw["REPEAT ".len()..].trim();
            let split = rest
                .find('{')
                .ok_or_else(|| "REPEAT is missing `{`".to_string())?;
            let count_text = rest[..split].trim();
            let count: usize = count_text
                .parse()
                .map_err(|_| "REPEAT count must be an integer".to_string())?;
            if count == 0 || count > MAX_REPEAT {
                return Err(format!("REPEAT count must be 1..={MAX_REPEAT}"));
            }
            let body = expand_repeat(lines, index)?;
            if out.len().saturating_add(body.len().saturating_mul(count)) > MAX_EXPANSION {
                return Err(format!("Expanded program exceeds {MAX_EXPANSION} lines"));
            }
            for _ in 0..count {
                out.extend(body.iter().cloned());
            }
            continue;
        }
        out.push(raw.to_string());
    }
    Ok(out)
}

fn parse_f32(text: &str, context: &str) -> Result<f32, String> {
    let value: f32 = text
        .parse()
        .map_err(|_| format!("{context}: invalid number '{text}'"))?;
    if !value.is_finite() {
        return Err(format!("{context}: non-finite values are not allowed"));
    }
    Ok(value)
}

pub fn compile(source: &str) -> Result<Timeline, String> {
    dsl::parse(source).map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .map(|diagnostic| diagnostic.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    let lines: Vec<&str> = source.lines().collect();
    let mut index = 0;
    let expanded = expand_repeat(&lines, &mut index).map_err(|error| format!("line ?: {error}"))?;
    if index != lines.len() {
        return Err("Unexpected unmatched closing brace".to_string());
    }

    let mut pos = Vec3::ZERO;
    let mut initial_pos = Vec3::ZERO;
    let mut heading = Vec3::Y;
    let mut cursor = 0.0f32;
    let mut active_layer = "default".to_string();
    let mut active_stroke: Option<usize> = None;
    let mut points: Vec<Point> = Vec::new();
    let mut strokes: Vec<Stroke> = Vec::new();
    let mut movements: Vec<Movement> = Vec::new();
    let mut events: Vec<Event> = Vec::new();
    let mut boundaries = vec![0.0f32];
    let mut names = HashMap::<(String, String), usize>::new();

    for (order, line) in expanded.iter().enumerate() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        match words[0] {
            "LAYER" => {
                if words.len() != 2 {
                    return Err(format!("line {}: LAYER expects a name", order + 1));
                }
                active_layer = words[1].to_string();
                boundaries.push(cursor);
            }
            "GOTO" => {
                if active_stroke.is_some() {
                    return Err(format!("line {}: GOTO inside an open stroke", order + 1));
                }
                if words.len() != 4 {
                    return Err(format!("line {}: GOTO expects x y z", order + 1));
                }
                pos = Vec3::new(
                    parse_f32(words[1], &format!("line {}", order + 1))?,
                    parse_f32(words[2], &format!("line {}", order + 1))?,
                    parse_f32(words[3], &format!("line {}", order + 1))?,
                );
                if !boundaries.iter().any(|boundary| *boundary > 0.0) && movements.is_empty() {
                    initial_pos = pos;
                }
            }
            "POINT" => {
                if words.len() != 4 || words[2] != "MATERIAL" {
                    return Err(format!("line {}: POINT name MATERIAL material", order + 1));
                }
                let name = words[1].to_string();
                if names
                    .insert(("POINT".to_string(), name.clone()), points.len())
                    .is_some()
                {
                    return Err(format!("line {}: duplicate POINT '{name}'", order + 1));
                }
                points.push(Point {
                    name,
                    layer: active_layer.clone(),
                    material: words[3].to_string(),
                    position: pos,
                    birth: cursor,
                });
                boundaries.push(cursor);
            }
            "BEGIN_STROKE" => {
                if active_stroke.is_some() {
                    return Err(format!(
                        "line {}: nested BEGIN_STROKE is not allowed",
                        order + 1
                    ));
                }
                if words.len() != 4 || words[2] != "MATERIAL" {
                    return Err(format!(
                        "line {}: BEGIN_STROKE name MATERIAL material",
                        order + 1
                    ));
                }
                let name = words[1].to_string();
                if names
                    .insert(("STROKE".to_string(), name.clone()), strokes.len())
                    .is_some()
                {
                    return Err(format!("line {}: duplicate STROKE '{name}'", order + 1));
                }
                strokes.push(Stroke {
                    name,
                    layer: active_layer.clone(),
                    material: words[3].to_string(),
                    vertices: vec![StrokeVertex {
                        position: pos,
                        birth: cursor,
                        stroke_u: 0.0,
                    }],
                });
                active_stroke = Some(strokes.len() - 1);
            }
            "END_STROKE" => {
                if words.len() != 1 {
                    return Err(format!("line {}: END_STROKE takes no arguments", order + 1));
                }
                active_stroke = None;
            }
            "FORWARD" | "UP" | "DOWN" => {
                if words.len() != 4 || words[2] != "OVER" {
                    return Err(format!(
                        "line {}: {} distance OVER seconds",
                        order + 1,
                        words[0]
                    ));
                }
                let distance = parse_f32(words[1], &format!("line {}", order + 1))?;
                let duration = parse_f32(words[3], &format!("line {}", order + 1))?;
                if duration < 0.0 {
                    return Err(format!("line {}: negative duration", order + 1));
                }
                let start_pos = pos;
                let end_pos = match words[0] {
                    "DOWN" => pos - Vec3::Z * distance,
                    "UP" => pos + Vec3::Z * distance,
                    _ => pos + heading * distance,
                };
                movements.push(Movement {
                    start: cursor,
                    end: cursor + duration,
                    from: start_pos,
                    to: end_pos,
                });
                boundaries.push(cursor);
                boundaries.push(cursor + duration);

                if let Some(stroke_index) = active_stroke {
                    let stroke = &mut strokes[stroke_index];
                    let steps = ((duration * 20.0).ceil() as usize).clamp(1, 400);
                    let start_cursor = cursor;
                    for step in 1..=steps {
                        let fraction = step as f32 / steps as f32;
                        let sample_time = start_cursor + duration * fraction;
                        let position = start_pos.lerp(end_pos, fraction);
                        stroke.vertices.push(StrokeVertex {
                            position,
                            birth: sample_time,
                            stroke_u: 0.0,
                        });
                    }
                    let mut cumulative = 0.0f32;
                    let mut prior = stroke.vertices.first().unwrap().position;
                    for vertex in &mut stroke.vertices {
                        let distance = vertex.position.distance(prior);
                        cumulative += distance;
                        prior = vertex.position;
                        vertex.stroke_u = 0.0;
                    }
                    let total = cumulative;
                    cumulative = 0.0;
                    prior = stroke.vertices.first().unwrap().position;
                    for vertex in &mut stroke.vertices {
                        cumulative += if vertex.position == prior {
                            0.0
                        } else {
                            vertex.position.distance(prior)
                        };
                        prior = vertex.position;
                        vertex.stroke_u = if total > 0.0 { cumulative / total } else { 0.0 };
                    }
                    if stroke.vertices.len() > MAX_GEOMETRY {
                        return Err(format!(
                            "line {}: geometry limit of {MAX_GEOMETRY} vertices exceeded",
                            order + 1
                        ));
                    }
                }
                pos = end_pos;
                cursor += duration;
            }
            "YAW" => {
                if words.len() != 2 {
                    return Err(format!("line {}: YAW expects degrees", order + 1));
                }
                let degrees = parse_f32(words[1], &format!("line {}", order + 1))?;
                let angle = degrees.to_radians();
                heading = glam::Quat::from_rotation_z(angle) * heading;
                heading = heading.normalize();
                boundaries.push(cursor);
            }
            "PITCH" => {
                if words.len() != 2 {
                    return Err(format!("line {}: PITCH expects degrees", order + 1));
                }
                let degrees = parse_f32(words[1], &format!("line {}", order + 1))?;
                let angle = degrees.to_radians();
                let right = heading.cross(Vec3::Z).normalize_or_zero();
                heading = (glam::Quat::from_axis_angle(right, angle) * heading).normalize();
                boundaries.push(cursor);
            }
            "WAIT" => {
                if words.len() != 2 {
                    return Err(format!("line {}: WAIT expects seconds", order + 1));
                }
                let duration = parse_f32(words[1], &format!("line {}", order + 1))?;
                if duration < 0.0 {
                    return Err(format!("line {}: negative duration", order + 1));
                }
                cursor += duration;
                boundaries.push(cursor);
            }
            "AT" | "OFFSET" => {
                if words.len() != 7 || words[2] != "SET" || words[5] != "MATERIAL" {
                    return Err(format!(
                        "line {}: {} time SET POINT|STROKE|LAYER name MATERIAL material",
                        order + 1,
                        words[0]
                    ));
                }
                let signed = parse_f32(words[1], &format!("line {}", order + 1))?;
                let kind = match words[3] {
                    "POINT" => TargetKind::Point,
                    "STROKE" => TargetKind::Stroke,
                    "LAYER" => TargetKind::Layer,
                    _ => return Err(format!("line {}: unknown event target kind", order + 1)),
                };
                let time = if words[0] == "AT" {
                    signed
                } else {
                    cursor + signed
                };
                if time < 0.0 {
                    return Err(format!("line {}: event before time zero", order + 1));
                }
                events.push(Event {
                    time,
                    kind,
                    name: words[4].to_string(),
                    material: words[6].to_string(),
                    order,
                });
                boundaries.push(time);
            }
            _ => {
                return Err(format!(
                    "line {}: unknown command '{}'",
                    order + 1,
                    words[0]
                ))
            }
        }
    }

    if active_stroke.is_some() {
        return Err("Program ends with an open stroke".to_string());
    }

    events.sort_by(|a, b| a.time.total_cmp(&b.time).then(a.order.cmp(&b.order)));
    boundaries.sort_by(f32::total_cmp);
    boundaries.dedup_by(|a, b| (*a - *b).abs() < 0.000_1);

    for event in &events {
        match event.kind {
            TargetKind::Point => {
                if let Some(point) = points.iter().find(|point| point.name == event.name) {
                    if event.time + 0.000_1 < point.birth {
                        return Err(format!(
                            "event target point '{}' is created after event time",
                            event.name
                        ));
                    }
                } else {
                    return Err(format!(
                        "event target point '{}' does not exist",
                        event.name
                    ));
                }
            }
            TargetKind::Stroke => {
                if let Some(stroke) = strokes.iter().find(|stroke| stroke.name == event.name) {
                    let birth = stroke
                        .vertices
                        .first()
                        .map(|vertex| vertex.birth)
                        .unwrap_or(cursor);
                    if event.time + 0.000_1 < birth {
                        return Err(format!(
                            "event target stroke '{}' is created after event time",
                            event.name
                        ));
                    }
                } else {
                    return Err(format!(
                        "event target stroke '{}' does not exist",
                        event.name
                    ));
                }
            }
            TargetKind::Layer => {
                if !points.iter().any(|point| point.layer == event.name)
                    && !strokes.iter().any(|stroke| stroke.layer == event.name)
                {
                    return Err(format!(
                        "event target layer '{}' does not exist",
                        event.name
                    ));
                }
            }
        }
    }

    let latest_event = events.iter().map(|event| event.time).fold(0.0f32, f32::max);
    let end = cursor.max(latest_event);
    boundaries.push(end);
    boundaries.sort_by(f32::total_cmp);
    boundaries.dedup_by(|a, b| (*a - *b).abs() < 0.000_1);

    Ok(Timeline {
        end,
        initial_pos,
        points,
        strokes,
        movements,
        events,
        boundaries,
    })
}

pub fn evaluate(timeline: &Timeline, time: f32) -> SceneState {
    let time = time.clamp(0.0, timeline.end);
    let mut wisp = timeline.initial_pos;
    for movement in &timeline.movements {
        if time >= movement.start && time <= movement.end {
            let fraction = if movement.end > movement.start {
                (time - movement.start) / (movement.end - movement.start)
            } else {
                1.0
            };
            wisp = movement.from.lerp(movement.to, fraction);
            break;
        }
        if time > movement.end {
            wisp = movement.to;
        }
    }

    let mut points = timeline.points.clone();
    let mut strokes = timeline.strokes.clone();

    for stroke in &mut strokes {
        stroke
            .vertices
            .retain(|vertex| vertex.birth <= time + 0.000_1);
    }
    for point in &mut points {
        if point.birth > time + 0.000_1 {
            point.material.clear();
        }
    }

    for event in timeline.events.iter().filter(|event| event.time <= time) {
        match event.kind {
            TargetKind::Point => {
                if let Some(point) = points.iter_mut().find(|point| point.name == event.name) {
                    point.material = event.material.clone();
                }
            }
            TargetKind::Stroke => {
                if let Some(stroke) = strokes.iter_mut().find(|stroke| stroke.name == event.name) {
                    stroke.material = event.material.clone();
                }
            }
            TargetKind::Layer => {
                for point in &mut points {
                    if point.layer == event.name {
                        point.material = event.material.clone();
                    }
                }
                for stroke in &mut strokes {
                    if stroke.layer == event.name {
                        stroke.material = event.material.clone();
                    }
                }
            }
        }
    }

    strokes.retain(|stroke| !stroke.vertices.is_empty());

    let active_movement = timeline
        .movements
        .iter()
        .find(|movement| time >= movement.start && time < movement.end)
        .cloned();

    SceneState {
        wisp,
        points,
        strokes,
        active_movement,
    }
}
