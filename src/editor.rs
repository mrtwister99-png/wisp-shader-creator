use crate::dsl::{
    self, Command, Diagnostic, Direction, EventTiming, Program, SourceSpan, Statement,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TileCategory {
    Move,
    Draw,
    Time,
    Layers,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub path: Vec<usize>,
    pub span: SourceSpan,
    pub category: TileCategory,
    pub command: Command,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EditorError {
    InvalidDraft,
    InvalidPath,
    MoveAcrossBlocks,
    Diagnostics(Vec<Diagnostic>),
}

#[derive(Clone, Debug)]
pub struct EditorModel {
    program: Program,
    source: String,
    draft_source: String,
    diagnostics: Option<Vec<Diagnostic>>,
}

impl EditorModel {
    pub fn from_source(source: &str) -> Result<Self, Vec<Diagnostic>> {
        let program = dsl::parse(source)?;
        Ok(Self {
            program,
            source: source.to_string(),
            draft_source: source.to_string(),
            diagnostics: None,
        })
    }

    pub fn program(&self) -> &Program {
        &self.program
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn draft_source(&self) -> &str {
        &self.draft_source
    }

    pub fn diagnostics(&self) -> Option<&[Diagnostic]> {
        self.diagnostics.as_deref()
    }

    pub fn has_invalid_draft(&self) -> bool {
        self.diagnostics.is_some()
    }

    pub fn update_source(&mut self, source: &str) -> Result<(), Vec<Diagnostic>> {
        self.draft_source = source.to_string();
        match dsl::parse(source) {
            Ok(program) => {
                self.program = program;
                self.source = source.to_string();
                self.diagnostics = None;
                Ok(())
            }
            Err(diagnostics) => {
                self.diagnostics = Some(diagnostics.clone());
                Err(diagnostics)
            }
        }
    }

    pub fn revert_draft(&mut self) {
        self.draft_source.clone_from(&self.source);
        self.diagnostics = None;
    }

    pub fn tiles(&self) -> Vec<Tile> {
        let mut tiles = Vec::new();
        flatten_tiles(&self.program.statements, &mut Vec::new(), &mut tiles);
        tiles
    }

    pub fn edit_command(&mut self, path: &[usize], command: Command) -> Result<(), EditorError> {
        self.ensure_valid()?;
        let mut program = self.program.clone();
        let statement =
            statement_at_mut(&mut program.statements, path).ok_or(EditorError::InvalidPath)?;
        statement.command = command;
        self.commit_program(program)
    }

    pub fn insert_after(&mut self, path: &[usize], command: Command) -> Result<(), EditorError> {
        self.insert_after_many(path, vec![command])
    }

    pub fn insert_after_many(
        &mut self,
        path: &[usize],
        commands: Vec<Command>,
    ) -> Result<(), EditorError> {
        self.ensure_valid()?;
        if commands.is_empty() {
            return Ok(());
        }
        let (parent, index) = path.split_at(path.len().saturating_sub(1));
        if path.is_empty() {
            return Err(EditorError::InvalidPath);
        }
        let mut program = self.program.clone();
        let statements =
            statement_list_mut(&mut program.statements, parent).ok_or(EditorError::InvalidPath)?;
        if index[0] >= statements.len() {
            return Err(EditorError::InvalidPath);
        }
        let span = statements[index[0]].span;
        let inserted = commands
            .into_iter()
            .map(|command| Statement { command, span })
            .collect::<Vec<_>>();
        statements.splice(index[0] + 1..index[0] + 1, inserted);
        self.commit_program(program)
    }

    pub fn append(&mut self, command: Command) -> Result<(), EditorError> {
        self.append_many(vec![command])
    }

    pub fn append_many(&mut self, commands: Vec<Command>) -> Result<(), EditorError> {
        self.ensure_valid()?;
        if commands.is_empty() {
            return Ok(());
        }
        let mut program = self.program.clone();
        let span = SourceSpan {
            start: self.source.len(),
            end: self.source.len(),
            line: self.source.lines().count().max(1),
            column: 1,
        };
        program.statements.extend(
            commands
                .into_iter()
                .map(|command| Statement { command, span }),
        );
        self.commit_program(program)
    }

    pub fn move_command(&mut self, from: &[usize], to: &[usize]) -> Result<(), EditorError> {
        self.ensure_valid()?;
        if from.is_empty() || to.is_empty() || from.len() != to.len() {
            return Err(EditorError::InvalidPath);
        }
        if from[..from.len() - 1] != to[..to.len() - 1] {
            return Err(EditorError::MoveAcrossBlocks);
        }
        let parent = &from[..from.len() - 1];
        let mut program = self.program.clone();
        let statements =
            statement_list_mut(&mut program.statements, parent).ok_or(EditorError::InvalidPath)?;
        let source_index = from[from.len() - 1];
        let target_index = to[to.len() - 1];
        if source_index >= statements.len() || target_index >= statements.len() {
            return Err(EditorError::InvalidPath);
        }
        let statement = statements.remove(source_index);
        statements.insert(target_index, statement);
        self.commit_program(program)
    }

    pub fn delete_command(&mut self, path: &[usize]) -> Result<(), EditorError> {
        self.ensure_valid()?;
        if path.is_empty() {
            return Err(EditorError::InvalidPath);
        }
        let mut program = self.program.clone();
        let parent = &path[..path.len() - 1];
        let index = path[path.len() - 1];
        let statements =
            statement_list_mut(&mut program.statements, parent).ok_or(EditorError::InvalidPath)?;
        if index >= statements.len() {
            return Err(EditorError::InvalidPath);
        }
        statements.remove(index);
        self.commit_program(program)
    }

    fn ensure_valid(&self) -> Result<(), EditorError> {
        if self.has_invalid_draft() {
            Err(EditorError::InvalidDraft)
        } else {
            Ok(())
        }
    }

    fn commit_program(&mut self, program: Program) -> Result<(), EditorError> {
        let source = format_program(&program);
        let parsed = dsl::parse(&source).map_err(EditorError::Diagnostics)?;
        self.program = parsed;
        self.source = source.clone();
        self.draft_source = source;
        self.diagnostics = None;
        Ok(())
    }
}

pub fn format_program(program: &Program) -> String {
    format_statements(&program.statements, 0)
}

fn format_statements(statements: &[Statement], depth: usize) -> String {
    let indent = "    ".repeat(depth);
    let mut output = String::new();
    for statement in statements {
        match &statement.command {
            Command::Repeat { count, body } => {
                output.push_str(&format!("{indent}REPEAT {count} {{\n"));
                output.push_str(&format_statements(body, depth + 1));
                output.push_str(&format!("{indent}}}\n"));
            }
            command => output.push_str(&format!("{indent}{}\n", format_command(command))),
        }
    }
    output
}

fn format_command(command: &Command) -> String {
    match command {
        Command::Layer { name } => format!("LAYER {name}"),
        Command::Goto { x, y, z } => {
            format!("GOTO {} {} {}", number(*x), number(*y), number(*z))
        }
        Command::Point { name, material } => format!("POINT {name} MATERIAL {material}"),
        Command::BeginStroke { name, material } => {
            format!("BEGIN_STROKE {name} MATERIAL {material}")
        }
        Command::EndStroke => "END_STROKE".to_string(),
        Command::Move {
            direction,
            distance,
            duration,
        } => {
            let direction = match direction {
                Direction::Forward => "FORWARD",
                Direction::Up => "UP",
                Direction::Down => "DOWN",
            };
            format!(
                "{direction} {} OVER {}",
                number(*distance),
                number(*duration)
            )
        }
        Command::Yaw { degrees } => format!("YAW {}", number(*degrees)),
        Command::Pitch { degrees } => format!("PITCH {}", number(*degrees)),
        Command::Wait { seconds } => format!("WAIT {}", number(*seconds)),
        Command::Repeat { .. } => unreachable!("repeat formatting is handled recursively"),
        Command::Event {
            timing,
            seconds,
            target,
            name,
            material,
        } => {
            let timing = match timing {
                EventTiming::At => "AT",
                EventTiming::Offset => "OFFSET",
            };
            let target = match target {
                dsl::TargetKind::Point => "POINT",
                dsl::TargetKind::Stroke => "STROKE",
                dsl::TargetKind::Layer => "LAYER",
            };
            format!(
                "{timing} {} SET {target} {name} MATERIAL {material}",
                number(*seconds)
            )
        }
    }
}

fn number(value: f32) -> String {
    value.to_string()
}

fn flatten_tiles(statements: &[Statement], prefix: &mut Vec<usize>, output: &mut Vec<Tile>) {
    for (index, statement) in statements.iter().enumerate() {
        prefix.push(index);
        output.push(Tile {
            path: prefix.clone(),
            span: statement.span,
            category: category(&statement.command),
            command: statement.command.clone(),
        });
        if let Command::Repeat { body, .. } = &statement.command {
            flatten_tiles(body, prefix, output);
        }
        prefix.pop();
    }
}

fn category(command: &Command) -> TileCategory {
    match command {
        Command::Layer { .. } => TileCategory::Layers,
        Command::Point { .. } | Command::BeginStroke { .. } | Command::EndStroke => {
            TileCategory::Draw
        }
        Command::Wait { .. } | Command::Event { .. } => TileCategory::Time,
        Command::Goto { .. }
        | Command::Move { .. }
        | Command::Yaw { .. }
        | Command::Pitch { .. }
        | Command::Repeat { .. } => TileCategory::Move,
    }
}

fn statement_at_mut<'a>(
    statements: &'a mut [Statement],
    path: &[usize],
) -> Option<&'a mut Statement> {
    let (&index, parent) = path.split_first()?;
    let statement = statements.get_mut(index)?;
    if parent.is_empty() {
        return Some(statement);
    }
    match &mut statement.command {
        Command::Repeat { body, .. } => statement_at_mut(body, parent),
        _ => None,
    }
}

fn statement_list_mut<'a>(
    statements: &'a mut Vec<Statement>,
    parent: &[usize],
) -> Option<&'a mut Vec<Statement>> {
    if parent.is_empty() {
        return Some(statements);
    }
    let (&index, rest) = parent.split_first()?;
    let statement = statements.get_mut(index)?;
    match &mut statement.command {
        Command::Repeat { body, .. } => {
            if rest.is_empty() {
                Some(body)
            } else {
                statement_list_mut(body, rest)
            }
        }
        _ => None,
    }
}
