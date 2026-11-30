use crate::dsl::{
    self, Command, Diagnostic, Direction, EventTiming, Program, SourceSpan, Statement, TargetKind,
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
    GroupExpected,
    DuplicateName,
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

    pub fn insert_after(
        &mut self,
        path: &[usize],
        command: Command,
    ) -> Result<Vec<usize>, EditorError> {
        self.insert_after_many(path, vec![command])
    }

    pub fn insert_into(
        &mut self,
        path: &[usize],
        command: Command,
    ) -> Result<Vec<usize>, EditorError> {
        self.insert_into_many(path, vec![command])
    }

    /// Inserts into the group at `path`: at the start of a REPEAT body, before
    /// the closing END_STROKE of a stroke, or after a move inside a stroke.
    /// Returns the path of the first inserted tile.
    pub fn insert_into_many(
        &mut self,
        path: &[usize],
        commands: Vec<Command>,
    ) -> Result<Vec<usize>, EditorError> {
        self.ensure_valid()?;
        if path.is_empty() {
            return Err(EditorError::InvalidPath);
        }
        if commands.is_empty() {
            return Ok(path.to_vec());
        }
        let (parent, last) = path.split_at(path.len() - 1);
        let mut program = self.program.clone();
        let statements =
            statement_list_mut(&mut program.statements, parent).ok_or(EditorError::InvalidPath)?;
        let index = last[0];
        if index >= statements.len() {
            return Err(EditorError::InvalidPath);
        }
        let span = statements[index].span;
        let kind = statements[index].command.clone();
        let inserted = commands
            .into_iter()
            .map(|command| Statement { command, span })
            .collect::<Vec<_>>();
        let count = inserted.len();
        let first_path = match kind {
            Command::Repeat { .. } => {
                let Command::Repeat { body, .. } = &mut statements[index].command else {
                    unreachable!("repeat command changed while inserting")
                };
                body.splice(0..0, inserted);
                let mut path = path.to_vec();
                path.push(0);
                path
            }
            Command::BeginStroke { .. } => {
                let end = statements[index + 1..]
                    .iter()
                    .position(|statement| matches!(statement.command, Command::EndStroke))
                    .map(|offset| index + 1 + offset)
                    .ok_or(EditorError::InvalidPath)?;
                statements.splice(end..end, inserted);
                let mut path = path.to_vec();
                *path.last_mut().unwrap() += 1;
                path
            }
            Command::Move { .. } | Command::Yaw { .. } | Command::Pitch { .. } => {
                let open = statements[..index].iter().rposition(|statement| {
                    matches!(statement.command, Command::BeginStroke { .. })
                });
                let Some(open) = open else {
                    return Err(EditorError::GroupExpected);
                };
                let closed = statements[index + 1..]
                    .iter()
                    .any(|statement| matches!(statement.command, Command::EndStroke));
                if !closed || open > index {
                    return Err(EditorError::GroupExpected);
                }
                statements.splice(index + 1..index + 1, inserted);
                let mut path = path.to_vec();
                *path.last_mut().unwrap() += 1;
                path
            }
            _ => return Err(EditorError::GroupExpected),
        };
        let _ = count;
        self.commit_program(program)?;
        Ok(first_path)
    }

    pub fn insert_after_many(
        &mut self,
        path: &[usize],
        commands: Vec<Command>,
    ) -> Result<Vec<usize>, EditorError> {
        self.ensure_valid()?;
        if path.is_empty() {
            return Err(EditorError::InvalidPath);
        }
        if commands.is_empty() {
            return Ok(path.to_vec());
        }
        let (parent, index) = path.split_at(path.len().saturating_sub(1));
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
        // Inserting after a stroke group means after its END_STROKE, not
        // between its boundaries.
        let (_, group_last) = stroke_bounds(statements, index[0]).unwrap_or((index[0], index[0]));
        let insertion = group_last + 1;
        statements.splice(insertion..insertion, inserted);
        let mut first_path = path.to_vec();
        *first_path.last_mut().unwrap() = insertion;
        self.commit_program(program)?;
        Ok(first_path)
    }

    pub fn append(&mut self, command: Command) -> Result<Vec<usize>, EditorError> {
        self.append_many(vec![command])
    }

    pub fn append_many(&mut self, commands: Vec<Command>) -> Result<Vec<usize>, EditorError> {
        self.ensure_valid()?;
        if commands.is_empty() {
            return Ok(Vec::new());
        }
        let mut program = self.program.clone();
        let start_index = program.statements.len();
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
        self.commit_program(program)?;
        Ok(vec![start_index])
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
        let (first, last) =
            stroke_bounds(statements, source_index).unwrap_or((source_index, source_index));
        if (first..=last).contains(&target_index) {
            return Ok(());
        }
        let block: Vec<Statement> = statements.drain(first..=last).collect();
        let width = last - first + 1;
        let insertion = if target_index < first {
            target_index
        } else {
            // Place the block directly after the target statement.
            (target_index + 1).saturating_sub(width)
        };
        let insertion = insertion.min(statements.len());
        statements.splice(insertion..insertion, block);
        self.commit_program(program)
    }

    /// Moves the selected tile one sibling up or down. A stroke moves as one
    /// complete group, so the whole BEGIN_STROKE .. END_STROKE block shifts.
    pub fn move_tile_by(&mut self, path: &[usize], up: bool) -> Result<(), EditorError> {
        self.ensure_valid()?;
        if path.is_empty() {
            return Err(EditorError::InvalidPath);
        }
        let (parent, last) = path.split_at(path.len() - 1);
        let mut program = self.program.clone();
        let statements =
            statement_list_mut(&mut program.statements, parent).ok_or(EditorError::InvalidPath)?;
        let index = last[0];
        if index >= statements.len() {
            return Err(EditorError::InvalidPath);
        }
        let (first, group_last) = stroke_bounds(statements, index).unwrap_or((index, index));
        if up {
            if first == 0 {
                return Ok(());
            }
            let previous = first - 1;
            let (previous_first, _) =
                stroke_bounds(statements, previous).unwrap_or((previous, previous));
            let block: Vec<Statement> = statements.drain(first..=group_last).collect();
            statements.splice(previous_first..previous_first, block);
        } else {
            if group_last + 1 >= statements.len() {
                return Ok(());
            }
            let next = group_last + 1;
            let (_, next_last) = stroke_bounds(statements, next).unwrap_or((next, next));
            let width = group_last - first + 1;
            let block: Vec<Statement> = statements.drain(first..=group_last).collect();
            let insertion = (next_last + 1).saturating_sub(width).min(statements.len());
            statements.splice(insertion..insertion, block);
        }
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
        // A stroke is one group: deleting either boundary removes the whole
        // BEGIN_STROKE .. END_STROKE block atomically.
        if let Some((first, last)) = stroke_bounds(statements, index) {
            statements.drain(first..=last);
        } else {
            statements.remove(index);
        }
        self.commit_program(program)
    }

    /// Names that exist for a target kind, in source order.
    pub fn target_names(&self, kind: TargetKind) -> Vec<String> {
        let mut names = Vec::new();
        collect_target_names(&self.program.statements, kind, &mut names);
        names
    }

    /// A default name that does not collide with an existing object.
    pub fn unique_name(&self, kind: TargetKind, base: &str) -> String {
        let existing = self.target_names(kind);
        if !existing.iter().any(|name| name == base) {
            return base.to_string();
        }
        for suffix in 2..1000 {
            let candidate = format!("{base}{suffix}");
            if !existing.iter().any(|name| name == &candidate) {
                return candidate;
            }
        }
        format!("{base}_{}", existing.len() + 1)
    }

    /// Renames an object and every event that references it, atomically.
    /// Rejects the rename when the new name is already taken.
    pub fn rename_target(
        &mut self,
        kind: TargetKind,
        old: &str,
        new: &str,
    ) -> Result<(), EditorError> {
        self.ensure_valid()?;
        let new = new.trim();
        if new.is_empty() {
            return Err(EditorError::InvalidPath);
        }
        if old == new {
            return Ok(());
        }
        if self.target_names(kind).iter().any(|name| name == new) {
            return Err(EditorError::DuplicateName);
        }
        let mut program = self.program.clone();
        rename_in_statements(&mut program.statements, kind, old, new);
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
    crate::text::source_number(value)
}

/// Sibling range of the stroke group that contains `index`, if any.
fn stroke_bounds(statements: &[Statement], index: usize) -> Option<(usize, usize)> {
    match statements.get(index).map(|statement| &statement.command) {
        Some(Command::BeginStroke { .. }) => {
            let end = statements[index + 1..]
                .iter()
                .position(|statement| matches!(statement.command, Command::EndStroke))?;
            Some((index, index + 1 + end))
        }
        Some(Command::EndStroke) => {
            let start = statements[..index]
                .iter()
                .rposition(|statement| matches!(statement.command, Command::BeginStroke { .. }))?;
            Some((start, index))
        }
        _ => None,
    }
}

fn collect_target_names(statements: &[Statement], kind: TargetKind, names: &mut Vec<String>) {
    for statement in statements {
        match &statement.command {
            Command::Point { name, .. } if kind == TargetKind::Point => names.push(name.clone()),
            Command::BeginStroke { name, .. } if kind == TargetKind::Stroke => {
                names.push(name.clone())
            }
            Command::Layer { name } if kind == TargetKind::Layer => names.push(name.clone()),
            Command::Repeat { body, .. } => collect_target_names(body, kind, names),
            _ => {}
        }
    }
}

fn rename_in_statements(statements: &mut [Statement], kind: TargetKind, old: &str, new: &str) {
    for statement in statements {
        match &mut statement.command {
            Command::Point { name, .. } if kind == TargetKind::Point => {
                if name == old {
                    name.clear();
                    name.push_str(new);
                }
            }
            Command::BeginStroke { name, .. } if kind == TargetKind::Stroke => {
                if name == old {
                    name.clear();
                    name.push_str(new);
                }
            }
            Command::Layer { name } if kind == TargetKind::Layer => {
                if name == old {
                    name.clear();
                    name.push_str(new);
                }
            }
            Command::Event {
                target,
                name: event_name,
                ..
            } if *target == kind => {
                if event_name == old {
                    event_name.clear();
                    event_name.push_str(new);
                }
            }
            Command::Repeat { body, .. } => rename_in_statements(body, kind, old, new),
            _ => {}
        }
    }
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
