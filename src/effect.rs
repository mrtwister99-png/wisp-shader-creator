//! Turning selected flights into one reusable effect, and adding placements.
//!
//! Everything here is plain AST and text work: the caller compiles the returned
//! source and replaces the open scene only after that succeeded, so a refused
//! creation leaves the project untouched. The file format stays the program
//! source, which is why an effect survives saving and loading without any
//! editor state.

use crate::dsl::{self, Command, Diagnostic, Statement, TargetKind};
use crate::editor::format_program;
use glam::Vec3;
use std::collections::HashMap;

/// Words the DSL already uses, so an effect name can never be read as a command.
const RESERVED: &[&str] = &[
    "LAYER",
    "GOTO",
    "POINT",
    "BEGIN_STROKE",
    "END_STROKE",
    "FORWARD",
    "UP",
    "DOWN",
    "OVER",
    "YAW",
    "PITCH",
    "WAIT",
    "REPEAT",
    "AT",
    "OFFSET",
    "SET",
    "MATERIAL",
    "POSE",
    "HEADING",
    "RIGHT",
    "FLIGHT",
    "EFFECT",
    "PLACE",
    "POS",
    "ROTATE",
];

pub fn validate_effect_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Název efektu nesmí být prázdný.".to_string());
    }
    let mut characters = name.chars();
    if characters
        .next()
        .is_some_and(|first| first.is_ascii_digit())
    {
        return Err("Název efektu nesmí začínat číslicí.".to_string());
    }
    if !name
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return Err(
            "Název efektu může obsahovat jen písmena bez diakritiky, číslice a podtržítko."
                .to_string(),
        );
    }
    if RESERVED.iter().any(|word| word.eq_ignore_ascii_case(name)) {
        return Err(format!(
            "Název `{name}` je příkaz jazyka. Zvolte jiný název efektu."
        ));
    }
    Ok(())
}

pub fn unique_effect_name<'a>(existing: impl Iterator<Item = &'a str>, base: &str) -> String {
    let existing: Vec<&str> = existing.collect();
    if !existing.iter().any(|name| *name == base) {
        return base.to_string();
    }
    for suffix in 2..1000 {
        let candidate = format!("{base}{suffix}");
        if !existing.iter().any(|name| *name == candidate) {
            return candidate;
        }
    }
    format!("{base}_{}", existing.len() + 1)
}

/// One `PLACE` line of the program.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacementInfo {
    pub path: Vec<usize>,
    pub effect: String,
    /// Which placement of that effect this is, in source order.
    pub index: usize,
    pub start: f32,
    pub position: [f32; 3],
    pub rotation: f32,
}

pub fn placements(statements: &[Statement]) -> Vec<PlacementInfo> {
    let mut counters: HashMap<String, usize> = HashMap::new();
    let mut result = Vec::new();
    for (index, statement) in statements.iter().enumerate() {
        if let Command::Place {
            effect,
            start,
            position,
            rotation,
        } = &statement.command
        {
            let count = counters.entry(effect.clone()).or_insert(0);
            let placement_index = *count;
            *count += 1;
            result.push(PlacementInfo {
                path: vec![index],
                effect: effect.clone(),
                index: placement_index,
                start: *start,
                position: *position,
                rotation: *rotation,
            });
        }
    }
    result
}

/// Flights of one effect definition, in source order.
pub fn effect_flights(statements: &[Statement], effect: &str) -> Vec<String> {
    statements
        .iter()
        .find_map(|statement| match &statement.command {
            Command::Effect { name, body } if name == effect => Some(
                body.iter()
                    .filter_map(|statement| match &statement.command {
                        Command::Flight { name, .. } => Some(name.clone()),
                        _ => None,
                    })
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default()
}

fn kind_label(kind: TargetKind) -> &'static str {
    match kind {
        TargetKind::Point => "bod",
        TargetKind::Stroke => "tah",
        TargetKind::Layer => "vrstvu",
    }
}

fn join_diagnostics(diagnostics: Vec<Diagnostic>) -> String {
    diagnostics
        .into_iter()
        .map(|diagnostic| diagnostic.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse(source: &str) -> Result<dsl::Program, String> {
    dsl::parse(source).map_err(join_diagnostics)
}

/// Objects a block creates, in source order.
fn created_targets(statements: &[Statement], output: &mut Vec<(TargetKind, String)>) {
    for statement in statements {
        match &statement.command {
            Command::Point { name, .. } => output.push((TargetKind::Point, name.clone())),
            Command::BeginStroke { name, .. } => output.push((TargetKind::Stroke, name.clone())),
            Command::Repeat { body, .. } => created_targets(body, output),
            _ => {}
        }
    }
}

/// Objects a block's events change, in source order. It descends into `FLIGHT`
/// bodies too, so the same walk finds an event that reaches into a flight from
/// outside it.
fn event_targets(statements: &[Statement], output: &mut Vec<(TargetKind, String)>) {
    for statement in statements {
        match &statement.command {
            Command::Event {
                target,
                name,
                seconds: _,
                ..
            } => output.push((*target, name.clone())),
            Command::Repeat { body, .. } | Command::Flight { body, .. } => {
                event_targets(body, output)
            }
            _ => {}
        }
    }
}

/// Absolute `AT` times inside a block, used to refuse an effect whose timing
/// would start before the effect's own zero.
fn absolute_event_times(statements: &[Statement], output: &mut Vec<f32>) {
    for statement in statements {
        match &statement.command {
            Command::Event {
                timing: dsl::EventTiming::At,
                seconds,
                ..
            } => output.push(*seconds),
            Command::Repeat { body, .. } => absolute_event_times(body, output),
            _ => {}
        }
    }
}

/// Rewrites one flight body into effect space: poses and jumps lose the origin
/// offset and absolute event times lose the effect's time zero.
fn relativize(statements: &[Statement], origin: Vec3, time_zero: f32) -> Vec<Statement> {
    statements
        .iter()
        .map(|statement| {
            let command = match &statement.command {
                Command::Pose {
                    x,
                    y,
                    z,
                    heading,
                    right,
                } => Command::Pose {
                    x: x - origin.x,
                    y: y - origin.y,
                    z: z - origin.z,
                    heading: *heading,
                    right: *right,
                },
                Command::Goto { x, y, z } => Command::Goto {
                    x: x - origin.x,
                    y: y - origin.y,
                    z: z - origin.z,
                },
                Command::Event {
                    timing: dsl::EventTiming::At,
                    seconds,
                    target,
                    name,
                    material,
                } => Command::Event {
                    timing: dsl::EventTiming::At,
                    seconds: seconds - time_zero,
                    target: *target,
                    name: name.clone(),
                    material: material.clone(),
                },
                Command::Repeat { count, body } => Command::Repeat {
                    count: *count,
                    body: relativize(body, origin, time_zero),
                },
                other => other.clone(),
            };
            Statement {
                command,
                span: statement.span,
            }
        })
        .collect()
}

/// Builds the effect definition and the first placement that keeps the scene
/// exactly as it was: the placement sits at the chosen origin, starts at the
/// earliest selected flight and is not rotated.
pub fn create_effect(
    source: &str,
    flights: &[String],
    name: &str,
    origin: Vec3,
) -> Result<String, String> {
    validate_effect_name(name)?;
    if flights.is_empty() {
        return Err("Vyberte aspoň jeden průlet.".to_string());
    }
    if origin.to_array().iter().any(|value| !value.is_finite()) {
        return Err("Počátek efektu musí být konečné číslo.".to_string());
    }
    let mut program = parse(source)?;
    if program.statements.iter().any(|statement| {
        matches!(&statement.command, Command::Effect { name: existing, .. } if existing == name)
    }) {
        return Err(format!("Efekt s názvem `{name}` už existuje."));
    }

    // Selected flights keep their source order, which keeps the drawing order
    // and every same-time event exactly as it was.
    let mut selected: Vec<usize> = Vec::new();
    for requested in flights {
        let index = program
            .statements
            .iter()
            .position(|statement| {
                matches!(&statement.command, Command::Flight { name, .. } if name == requested)
            })
            .ok_or_else(|| format!("Průlet `{requested}` v programu není."))?;
        if !selected.contains(&index) {
            selected.push(index);
        }
    }
    selected.sort_unstable();

    // The same statements already unpacked; every index was found by matching a
    // `FLIGHT`, so this holds the whole selection.
    let picked = selected
        .iter()
        .filter_map(|index| match &program.statements[*index].command {
            Command::Flight {
                name,
                start,
                layer,
                body,
            } => Some((name.as_str(), *start, layer.as_str(), body.as_slice())),
            _ => None,
        })
        .collect::<Vec<_>>();

    // (kind, name, flight that creates it) for the whole selection.
    let mut created: Vec<(TargetKind, String, String)> = Vec::new();
    let mut first_start = f32::INFINITY;
    for (flight_name, start, _, body) in &picked {
        first_start = first_start.min(*start);
        let mut own = Vec::new();
        created_targets(body, &mut own);

        // A flight may only use objects the selection itself creates.
        let mut referenced = Vec::new();
        event_targets(body, &mut referenced);
        for (kind, target) in &referenced {
            if *kind == TargetKind::Layer {
                continue;
            }
            if own
                .iter()
                .any(|(own_kind, own_name)| own_kind == kind && own_name == target)
            {
                continue;
            }
            return Err(format!(
                "Průlet `{flight_name}` odkazuje na {} `{target}`, který vzniká mimo výběr. Efekt by závisel na zbytku programu.",
                kind_label(*kind)
            ));
        }
        created.extend(
            own.into_iter()
                .map(|(kind, name)| (kind, name, (*flight_name).to_string())),
        );
    }

    // The surrounding program may not reach into the selected flights either.
    for (index, statement) in program.statements.iter().enumerate() {
        if selected.contains(&index) {
            continue;
        }
        let mut referenced = Vec::new();
        event_targets(std::slice::from_ref(statement), &mut referenced);
        for (kind, target) in referenced {
            if let Some((_, _, owner)) = created
                .iter()
                .find(|(kind_created, name, _)| *kind_created == kind && *name == target)
            {
                return Err(format!(
                    "Program mimo výběr odkazuje na {} `{target}` z průletu `{owner}`. Přesuňte odkaz do výběru, nebo ho zrušte.",
                    kind_label(kind)
                ));
            }
        }
    }

    let mut effect_body = Vec::new();
    for (slot, picked) in selected.iter().zip(&picked) {
        let (flight_name, start, layer, body) = *picked;
        let mut times = Vec::new();
        absolute_event_times(body, &mut times);
        if let Some(time) = times.iter().find(|time| **time < first_start - 1e-6) {
            return Err(format!(
                "Průlet `{flight_name}` má událost v čase {} s, což je před časovou nulou efektu ({} s). Posuňte událost nebo začátek průletu.",
                crate::text::decimal(*time),
                crate::text::decimal(first_start)
            ));
        }
        effect_body.push(Statement {
            command: Command::Flight {
                name: flight_name.to_string(),
                start: start - first_start,
                layer: layer.to_string(),
                body: relativize(body, origin, first_start),
            },
            span: program.statements[*slot].span,
        });
    }

    let first_index = selected[0];
    let span = program.statements[first_index].span;
    let mut position = 0;
    program.statements.retain(|_| {
        let keep = !selected.contains(&position);
        position += 1;
        keep
    });
    program.statements.insert(
        first_index,
        Statement {
            command: Command::Effect {
                name: name.to_string(),
                body: effect_body,
            },
            span,
        },
    );
    program.statements.insert(
        first_index + 1,
        Statement {
            command: Command::Place {
                effect: name.to_string(),
                start: first_start,
                position: origin.to_array(),
                rotation: 0.0,
            },
            span,
        },
    );

    let text = format_program(&program);
    parse(&text)?;
    Ok(text)
}

/// Adds another placement of an existing effect. Time zero of the definition is
/// unchanged, so the copies keep their internal timing.
pub fn insert_placement(
    source: &str,
    effect: &str,
    start: f32,
    position: Vec3,
    rotation: f32,
) -> Result<String, String> {
    let mut program = parse(source)?;
    let definition = program
        .statements
        .iter()
        .find(|statement| {
            matches!(&statement.command, Command::Effect { name, .. } if name == effect)
        })
        .ok_or_else(|| format!("Efekt `{effect}` v programu není."))?;
    // The new placement is the last line, so it reuses the last span in the
    // source; the definition's own span covers the impossible empty case.
    let span = program
        .statements
        .last()
        .map(|statement| statement.span)
        .unwrap_or(definition.span);
    program.statements.push(Statement {
        command: Command::Place {
            effect: effect.to_string(),
            start,
            position: position.to_array(),
            rotation,
        },
        span,
    });
    let text = format_program(&program);
    parse(&text)?;
    Ok(text)
}

/// Removes a placement line. Used by the panel when an author wants the extra
/// copy gone without touching the definition.
pub fn remove_placement(source: &str, path: &[usize]) -> Result<String, String> {
    let mut program = parse(source)?;
    let Some(&index) = path.first() else {
        return Err("Umístění už v programu není.".to_string());
    };
    if !matches!(
        program
            .statements
            .get(index)
            .map(|statement| &statement.command),
        Some(Command::Place { .. })
    ) {
        return Err("Vybraný řádek není umístění efektu.".to_string());
    }
    program.statements.remove(index);
    let text = format_program(&program);
    parse(&text)?;
    Ok(text)
}
