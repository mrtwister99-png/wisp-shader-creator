use std::collections::HashSet;

pub const MAX_REPEAT: usize = 10_000;
pub const MAX_EXPANSION: usize = 100_000;
pub const MAX_GEOMETRY: usize = 250_000;
const MAX_REPEAT_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceSpan {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    pub message: String,
    pub span: SourceSpan,
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "line {}:{}: {}",
            self.span.line, self.span.column, self.message
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub statements: Vec<Statement>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Statement {
    pub command: Command,
    pub span: SourceSpan,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    Forward,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TargetKind {
    Point,
    Stroke,
    Layer,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventTiming {
    At,
    Offset,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Layer {
        name: String,
    },
    Goto {
        x: f32,
        y: f32,
        z: f32,
    },
    Point {
        name: String,
        material: String,
    },
    BeginStroke {
        name: String,
        material: String,
    },
    EndStroke,
    Move {
        direction: Direction,
        distance: f32,
        duration: f32,
    },
    Yaw {
        degrees: f32,
    },
    Pitch {
        degrees: f32,
    },
    Wait {
        seconds: f32,
    },
    Repeat {
        count: usize,
        body: Vec<Statement>,
    },
    Event {
        timing: EventTiming,
        seconds: f32,
        target: TargetKind,
        name: String,
        material: String,
    },
}

#[derive(Clone, Debug)]
struct Token {
    text: String,
    span: SourceSpan,
}

fn diagnostic(token: &Token, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        message: message.into(),
        span: token.span,
    }
}

fn tokenize(source: &str) -> Vec<Vec<Token>> {
    let mut result = Vec::new();
    let mut offset = 0;
    for (line_index, raw_line) in source.split_inclusive('\n').enumerate() {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        let comment = [line.find('#'), line.find("//")]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(line.len());
        let content = &line[..comment];
        let mut tokens = Vec::new();
        let mut cursor = 0;
        while cursor < content.len() {
            let character = content[cursor..].chars().next().unwrap();
            if character.is_whitespace() {
                cursor += character.len_utf8();
                continue;
            }
            let start = cursor;
            if character == '{' || character == '}' {
                cursor += character.len_utf8();
            } else {
                while cursor < content.len() {
                    let current = content[cursor..].chars().next().unwrap();
                    if current.is_whitespace() || current == '{' || current == '}' {
                        break;
                    }
                    cursor += current.len_utf8();
                }
            }
            let column = content[..start].chars().count() + 1;
            tokens.push(Token {
                text: content[start..cursor].to_string(),
                span: SourceSpan {
                    start: offset + start,
                    end: offset + cursor,
                    line: line_index + 1,
                    column,
                },
            });
        }
        result.push(tokens);
        offset += raw_line.len();
    }
    if source.is_empty() {
        result.push(Vec::new());
    }
    result
}

struct Parser {
    lines: Vec<Vec<Token>>,
    index: usize,
}

impl Parser {
    fn parse_block(
        &mut self,
        repeat_header: Option<Token>,
        depth: usize,
    ) -> Result<Vec<Statement>, Diagnostic> {
        let mut statements = Vec::new();
        while self.index < self.lines.len() {
            let tokens = &self.lines[self.index];
            self.index += 1;
            if tokens.is_empty() {
                continue;
            }
            if tokens[0].text == "}" {
                if repeat_header.is_none() {
                    return Err(diagnostic(&tokens[0], "Unexpected closing `}`"));
                }
                if tokens.len() != 1 {
                    return Err(diagnostic(
                        &tokens[1],
                        "Unexpected tokens after closing `}`",
                    ));
                }
                return Ok(statements);
            }

            if tokens[0].text == "REPEAT" {
                if depth >= MAX_REPEAT_DEPTH {
                    return Err(diagnostic(
                        &tokens[0],
                        format!("REPEAT nesting exceeds {MAX_REPEAT_DEPTH} levels"),
                    ));
                }
                let repeat_token = tokens[0].clone();
                if tokens.len() != 3 || tokens[2].text != "{" {
                    return Err(diagnostic(
                        &repeat_token,
                        "REPEAT syntax is `REPEAT count {`",
                    ));
                }
                let count_token = tokens[1].clone();
                let count = count_token
                    .text
                    .parse::<usize>()
                    .map_err(|_| diagnostic(&count_token, "REPEAT count must be an integer"))?;
                if !(1..=MAX_REPEAT).contains(&count) {
                    return Err(diagnostic(
                        &count_token,
                        format!("REPEAT count must be 1..={MAX_REPEAT}"),
                    ));
                }
                let body = self.parse_block(Some(repeat_token.clone()), depth + 1)?;
                statements.push(Statement {
                    command: Command::Repeat { count, body },
                    span: repeat_token.span,
                });
                continue;
            }

            statements.push(parse_command(tokens)?);
        }

        if let Some(header) = repeat_header {
            return Err(diagnostic(&header, "REPEAT block is missing closing `}`"));
        }
        Ok(statements)
    }
}

fn parse_number(token: &Token, label: &str) -> Result<f32, Diagnostic> {
    let value = token
        .text
        .parse::<f32>()
        .map_err(|_| diagnostic(token, format!("{label} must be a number")))?;
    if !value.is_finite() {
        return Err(diagnostic(
            token,
            format!("{label} must be a finite number"),
        ));
    }
    Ok(value)
}

fn parse_command(tokens: &[Token]) -> Result<Statement, Diagnostic> {
    let command_token = &tokens[0];
    let require_len = |expected: usize, usage: &str| {
        if tokens.len() == expected {
            Ok(())
        } else {
            Err(diagnostic(command_token, format!("Expected `{usage}`")))
        }
    };
    let name = |index: usize| -> Result<String, Diagnostic> {
        tokens
            .get(index)
            .map(|token| token.text.clone())
            .ok_or_else(|| diagnostic(command_token, "Missing command argument"))
    };
    let number = |index: usize, label: &str| -> Result<f32, Diagnostic> {
        tokens
            .get(index)
            .ok_or_else(|| diagnostic(command_token, "Missing numeric argument"))
            .and_then(|token| parse_number(token, label))
    };

    let command = match command_token.text.as_str() {
        "LAYER" => {
            require_len(2, "LAYER name")?;
            Command::Layer { name: name(1)? }
        }
        "GOTO" => {
            require_len(4, "GOTO x y z")?;
            Command::Goto {
                x: number(1, "GOTO x")?,
                y: number(2, "GOTO y")?,
                z: number(3, "GOTO z")?,
            }
        }
        "POINT" | "BEGIN_STROKE" => {
            let usage = if command_token.text == "POINT" {
                "POINT name MATERIAL material"
            } else {
                "BEGIN_STROKE name MATERIAL material"
            };
            require_len(4, usage)?;
            if tokens[2].text != "MATERIAL" {
                return Err(diagnostic(&tokens[2], "Expected `MATERIAL`"));
            }
            if command_token.text == "POINT" {
                Command::Point {
                    name: name(1)?,
                    material: name(3)?,
                }
            } else {
                Command::BeginStroke {
                    name: name(1)?,
                    material: name(3)?,
                }
            }
        }
        "END_STROKE" => {
            require_len(1, "END_STROKE")?;
            Command::EndStroke
        }
        "FORWARD" | "UP" | "DOWN" => {
            require_len(4, "MOVE distance OVER seconds")?;
            if tokens[2].text != "OVER" {
                return Err(diagnostic(&tokens[2], "Expected `OVER`"));
            }
            let duration = number(3, "movement duration")?;
            if duration < 0.0 {
                return Err(diagnostic(
                    &tokens[3],
                    "Movement duration cannot be negative",
                ));
            }
            let direction = match command_token.text.as_str() {
                "FORWARD" => Direction::Forward,
                "UP" => Direction::Up,
                _ => Direction::Down,
            };
            Command::Move {
                direction,
                distance: number(1, "movement distance")?,
                duration,
            }
        }
        "YAW" | "PITCH" => {
            require_len(2, "YAW|PITCH degrees")?;
            let degrees = number(1, "angle")?;
            if command_token.text == "YAW" {
                Command::Yaw { degrees }
            } else {
                Command::Pitch { degrees }
            }
        }
        "WAIT" => {
            require_len(2, "WAIT seconds")?;
            let seconds = number(1, "wait duration")?;
            if seconds < 0.0 {
                return Err(diagnostic(&tokens[1], "Wait duration cannot be negative"));
            }
            Command::Wait { seconds }
        }
        "AT" | "OFFSET" => {
            require_len(
                7,
                "AT|OFFSET seconds SET POINT|STROKE|LAYER name MATERIAL material",
            )?;
            if tokens[2].text != "SET" || tokens[5].text != "MATERIAL" {
                return Err(diagnostic(
                    command_token,
                    "Expected `SET ... MATERIAL material`",
                ));
            }
            let timing = if command_token.text == "AT" {
                EventTiming::At
            } else {
                EventTiming::Offset
            };
            let seconds = number(1, "event time")?;
            if timing == EventTiming::At && seconds < 0.0 {
                return Err(diagnostic(
                    &tokens[1],
                    "Absolute event time cannot be negative",
                ));
            }
            let target = match tokens[3].text.as_str() {
                "POINT" => TargetKind::Point,
                "STROKE" => TargetKind::Stroke,
                "LAYER" => TargetKind::Layer,
                _ => return Err(diagnostic(&tokens[3], "Unknown event target kind")),
            };
            Command::Event {
                timing,
                seconds,
                target,
                name: name(4)?,
                material: name(6)?,
            }
        }
        _ => {
            return Err(diagnostic(
                command_token,
                format!("Unknown command `{}`", command_token.text),
            ))
        }
    };

    let last = tokens.last().unwrap();
    Ok(Statement {
        command,
        span: SourceSpan {
            start: command_token.span.start,
            end: last.span.end,
            line: command_token.span.line,
            column: command_token.span.column,
        },
    })
}

fn expanded_command_count(statements: &[Statement]) -> Option<usize> {
    statements.iter().try_fold(0usize, |total, statement| {
        let count = match &statement.command {
            Command::Repeat { count, body } => {
                let body_count = expanded_command_count(body)?;
                1usize.checked_add(body_count.checked_mul(*count)?)?
            }
            _ => 1,
        };
        total.checked_add(count)
    })
}

#[derive(Default)]
struct ValidationState {
    active_stroke: Option<SourceSpan>,
    names: HashSet<(TargetKind, String)>,
    geometry_vertices: usize,
}

fn validate_expanded(
    statements: &[Statement],
    state: &mut ValidationState,
) -> Result<(), Diagnostic> {
    for statement in statements {
        match &statement.command {
            Command::Repeat { count, body } => {
                for _ in 0..*count {
                    validate_expanded(body, state)?;
                }
            }
            Command::Goto { .. } if state.active_stroke.is_some() => {
                return Err(Diagnostic {
                    message: "GOTO is not allowed inside an open stroke".to_string(),
                    span: statement.span,
                });
            }
            Command::Point { name, .. } => {
                if !state.names.insert((TargetKind::Point, name.clone())) {
                    return Err(Diagnostic {
                        message: format!("duplicate POINT name `{name}`"),
                        span: statement.span,
                    });
                }
                state.geometry_vertices = state.geometry_vertices.saturating_add(1);
            }
            Command::BeginStroke { name, .. } => {
                if state.active_stroke.is_some() {
                    return Err(Diagnostic {
                        message: "BEGIN_STROKE cannot be nested".to_string(),
                        span: statement.span,
                    });
                }
                if !state.names.insert((TargetKind::Stroke, name.clone())) {
                    return Err(Diagnostic {
                        message: format!("duplicate STROKE name `{name}`"),
                        span: statement.span,
                    });
                }
                state.active_stroke = Some(statement.span);
                state.geometry_vertices = state.geometry_vertices.saturating_add(1);
            }
            Command::EndStroke => {
                if state.active_stroke.take().is_none() {
                    return Err(Diagnostic {
                        message: "END_STROKE has no matching BEGIN_STROKE".to_string(),
                        span: statement.span,
                    });
                }
            }
            Command::Move { duration, .. } if state.active_stroke.is_some() => {
                let vertices = ((*duration * 20.0).ceil() as usize).clamp(1, 400);
                state.geometry_vertices = state.geometry_vertices.saturating_add(vertices);
            }
            _ => {}
        }

        if state.geometry_vertices > MAX_GEOMETRY {
            return Err(Diagnostic {
                message: format!("geometry limit of {MAX_GEOMETRY} vertices exceeded"),
                span: statement.span,
            });
        }
    }
    Ok(())
}

pub fn parse(source: &str) -> Result<Program, Vec<Diagnostic>> {
    let mut parser = Parser {
        lines: tokenize(source),
        index: 0,
    };
    let statements = parser.parse_block(None, 0).map_err(|error| vec![error])?;
    let expanded = expanded_command_count(&statements).ok_or_else(|| {
        vec![Diagnostic {
            message: format!("expanded command limit of {MAX_EXPANSION} exceeded"),
            span: statements.first().map_or(
                SourceSpan {
                    start: 0,
                    end: 0,
                    line: 1,
                    column: 1,
                },
                |statement| statement.span,
            ),
        }]
    })?;
    if expanded > MAX_EXPANSION {
        return Err(vec![Diagnostic {
            message: format!("expanded command limit of {MAX_EXPANSION} exceeded"),
            span: statements.first().map_or(
                SourceSpan {
                    start: 0,
                    end: 0,
                    line: 1,
                    column: 1,
                },
                |statement| statement.span,
            ),
        }]);
    }

    let mut state = ValidationState::default();
    validate_expanded(&statements, &mut state).map_err(|error| vec![error])?;
    if let Some(span) = state.active_stroke {
        return Err(vec![Diagnostic {
            message: "Program ends with an open stroke".to_string(),
            span,
        }]);
    }
    Ok(Program { statements })
}
