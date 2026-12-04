use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

const MAX_SOURCE_BYTES: usize = 16_384;
const MAX_TOKENS: usize = 4_096;
const MAX_STATEMENTS: usize = 256;
const MAX_EXPRESSION_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaterialRule {
    pub name: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MaterialDiagnostic {
    pub message: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompiledMaterial {
    pub source: String,
    pub wgsl_source: String,
}

#[derive(Clone, Debug, Default)]
pub struct MaterialRegistry {
    active: BTreeMap<String, CompiledMaterial>,
}

impl MaterialRegistry {
    pub fn from_rules(rules: &[MaterialRule]) -> Result<Self, Vec<MaterialDiagnostic>> {
        let mut registry = Self::default();
        for rule in rules {
            registry.update(&rule.name, &rule.source)?;
        }
        Ok(registry)
    }

    pub fn update(&mut self, name: &str, source: &str) -> Result<(), Vec<MaterialDiagnostic>> {
        let compiled = compile_rule(source)?;
        self.active.insert(name.to_string(), compiled);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&CompiledMaterial> {
        self.active.get(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &CompiledMaterial)> {
        self.active
            .iter()
            .map(|(name, material)| (name.as_str(), material))
    }

    pub fn signature(&self) -> String {
        self.active
            .iter()
            .map(|(name, material)| format!("{}:{}:{}\n", name.len(), name, material.wgsl_source))
            .collect()
    }
}

/// The longest material name accepted. Names travel through the DSL as a
/// single token, so they stay short and readable.
pub const MAX_MATERIAL_NAME_CHARS: usize = 32;

/// A brand new material must be valid, usable and visibly its own colour, so a
/// fresh rule never looks like an accident.
pub const NEW_MATERIAL_SOURCE: &str = "color = vec3(0.35, 0.85, 0.95);\nemission = 1.6;";

/// Example material authored in this milestone: a freshly drawn part is warm
/// and bright, an older part cools into blue. The transition comes from
/// `age`, the time since the vertex was drawn, so it survives moving a flight
/// to a later scene time: the newly drawn tip always starts light.
pub const COOLING_SPARK_SOURCE: &str = r#"// Čerstvá část je světlá, starší chladne do modré. Rozhoduje stáří (age).
let heat = smoothstep(0.0, 1.4, age);
color = mix(vec3(1.0, 0.93, 0.72), vec3(0.05, 0.25, 0.9), heat);
emission = 2.8 + (0.5 - 2.8) * heat;"#;

pub fn cooling_spark_rule() -> MaterialRule {
    MaterialRule {
        name: "chladnouci_jiskra".to_string(),
        source: COOLING_SPARK_SOURCE.to_string(),
    }
}

/// Material names are written into the DSL verbatim, so they must be one
/// plain token: a letter or underscore, then letters, digits or underscores.
/// Diacritics are refused rather than transliterated, because the DSL and the
/// project file would then disagree about the same material.
pub fn validate_material_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Název materiálu nesmí být prázdný.".to_string());
    }
    if name.trim() != name {
        return Err("Název materiálu nesmí začínat ani končit mezerou.".to_string());
    }
    if name.chars().count() > MAX_MATERIAL_NAME_CHARS {
        return Err(format!(
            "Název materiálu může mít nejvýš {MAX_MATERIAL_NAME_CHARS} znaků."
        ));
    }
    let mut characters = name.chars();
    let first = characters.next().expect("empty names are refused above");
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err("Název materiálu musí začínat písmenem nebo podtržítkem.".to_string());
    }
    if !characters.all(|character| character.is_ascii_alphanumeric() || character == '_') {
        return Err(
            "Název materiálu smí obsahovat jen písmena bez diakritiky, číslice a podtržítko."
                .to_string(),
        );
    }
    Ok(())
}

/// Returns `base`, or `base_2`, `base_3`, … so a new material never collides
/// with a name that is already in the project.
pub fn unique_material_name<'a>(existing: impl IntoIterator<Item = &'a str>, base: &str) -> String {
    let names = existing.into_iter().collect::<Vec<_>>();
    if !names.contains(&base) {
        return base.to_string();
    }
    let mut index = 2usize;
    loop {
        let candidate = format!("{base}_{index}");
        if !names.contains(&candidate.as_str()) {
            return candidate;
        }
        index += 1;
    }
}

pub fn default_materials() -> Vec<MaterialRule> {
    vec![
        MaterialRule {
            name: "cyan".to_string(),
            source: "color = vec3(0.03, 0.65, 0.95);\nemission = 2.0;".to_string(),
        },
        MaterialRule {
            name: "pink".to_string(),
            source: "color = vec3(1.0, 0.08, 0.55);\nemission = 2.2;".to_string(),
        },
        MaterialRule {
            name: "pulse".to_string(),
            source: r#"let phase = fract(stroke_u - time * 0.4);
let distance = abs(phase - 0.5);
let band = 1.0 - smoothstep(0.02, 0.12, distance);
color = mix(vec3(0.03, 0.12, 0.22), vec3(1.0, 0.12, 0.72), band);
emission = 0.35 + 2.5 * band;"#
                .to_string(),
        },
    ]
}

pub fn compile_rule(source: &str) -> Result<CompiledMaterial, Vec<MaterialDiagnostic>> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(vec![MaterialDiagnostic {
            message: "Material rule exceeds 16 KB".to_string(),
            start: MAX_SOURCE_BYTES,
            end: source.len(),
        }]);
    }

    let tokens = lex(source)?;
    let mut parser = Parser::new(tokens);
    let wgsl_source = parser.parse_rule()?;
    let validation_source = format!(
        "struct MaterialResult {{\n    color: vec3<f32>,\n    emission: f32,\n}}\n{wgsl_source}"
    );
    validate_wgsl(&validation_source, source.len())?;

    Ok(CompiledMaterial {
        source: source.to_string(),
        wgsl_source,
    })
}

pub fn compile_expression(source: &str) -> Result<String, String> {
    compile_rule(source)
        .map(|compiled| compiled.wgsl_source)
        .map_err(|diagnostics| {
            diagnostics
                .into_iter()
                .map(|diagnostic| diagnostic.message)
                .collect::<Vec<_>>()
                .join("\n")
        })
}

fn validate_wgsl(source: &str, source_len: usize) -> Result<(), Vec<MaterialDiagnostic>> {
    let module = naga::front::wgsl::parse_str(source).map_err(|error| {
        vec![MaterialDiagnostic {
            message: format!(
                "Generated WGSL is invalid: {}",
                error.emit_to_string(source)
            ),
            start: 0,
            end: source_len,
        }]
    })?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map_err(|error| {
        vec![MaterialDiagnostic {
            message: format!("Generated WGSL failed validation: {error}"),
            start: 0,
            end: source_len,
        }]
    })?;
    Ok(())
}

#[derive(Clone, Debug)]
struct Token {
    kind: TokenKind,
    start: usize,
    end: usize,
}

#[derive(Clone, Debug)]
enum TokenKind {
    Identifier(String),
    Number(f32),
    Plus,
    Minus,
    Star,
    Slash,
    LeftParen,
    RightParen,
    Comma,
    Equal,
    Semicolon,
    End,
}

fn lex(source: &str) -> Result<Vec<Token>, Vec<MaterialDiagnostic>> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte.is_ascii_whitespace() {
            index += 1;
            continue;
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'/') {
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
            continue;
        }
        let start = index;
        let kind = match byte {
            b'+' => {
                index += 1;
                TokenKind::Plus
            }
            b'-' => {
                index += 1;
                TokenKind::Minus
            }
            b'*' => {
                index += 1;
                TokenKind::Star
            }
            b'/' => {
                index += 1;
                TokenKind::Slash
            }
            b'(' => {
                index += 1;
                TokenKind::LeftParen
            }
            b')' => {
                index += 1;
                TokenKind::RightParen
            }
            b',' => {
                index += 1;
                TokenKind::Comma
            }
            b'=' => {
                index += 1;
                TokenKind::Equal
            }
            b';' => {
                index += 1;
                TokenKind::Semicolon
            }
            b'0'..=b'9' | b'.'
                if byte != b'.' || bytes.get(index + 1).is_some_and(u8::is_ascii_digit) =>
            {
                index = scan_number(bytes, index);
                let text = &source[start..index];
                let value = text.parse::<f32>().map_err(|_| {
                    vec![MaterialDiagnostic {
                        message: format!("Invalid numeric literal '{text}'"),
                        start,
                        end: index,
                    }]
                })?;
                if !value.is_finite() {
                    return Err(vec![MaterialDiagnostic {
                        message: "Numeric literals must be finite".to_string(),
                        start,
                        end: index,
                    }]);
                }
                TokenKind::Number(value)
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                index += 1;
                while bytes
                    .get(index)
                    .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
                {
                    index += 1;
                }
                TokenKind::Identifier(source[start..index].to_string())
            }
            _ => {
                return Err(vec![MaterialDiagnostic {
                    message: format!("Unsupported character '{}'", byte as char),
                    start,
                    end: start + 1,
                }])
            }
        };
        tokens.push(Token {
            kind,
            start,
            end: index,
        });
        if tokens.len() > MAX_TOKENS {
            return Err(vec![MaterialDiagnostic {
                message: "Material rule exceeds the token limit".to_string(),
                start,
                end: index,
            }]);
        }
    }
    tokens.push(Token {
        kind: TokenKind::End,
        start: source.len(),
        end: source.len(),
    });
    Ok(tokens)
}

fn scan_number(bytes: &[u8], mut index: usize) -> usize {
    while bytes.get(index).is_some_and(u8::is_ascii_digit) {
        index += 1;
    }
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
    }
    if matches!(bytes.get(index), Some(b'e' | b'E')) {
        index += 1;
        if matches!(bytes.get(index), Some(b'+' | b'-')) {
            index += 1;
        }
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
    }
    index
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ValueType {
    Scalar,
    Vec3,
}

#[derive(Clone, Debug)]
struct TypedExpression {
    value_type: ValueType,
    wgsl: String,
}

struct Parser {
    tokens: Vec<Token>,
    index: usize,
    variables: HashMap<String, ValueType>,
    statements: Vec<String>,
    assigned_color: bool,
    assigned_emission: bool,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            index: 0,
            variables: HashMap::from([
                ("time".to_string(), ValueType::Scalar),
                ("age".to_string(), ValueType::Scalar),
                ("stroke_u".to_string(), ValueType::Scalar),
                ("position".to_string(), ValueType::Vec3),
                ("color".to_string(), ValueType::Vec3),
                ("emission".to_string(), ValueType::Scalar),
            ]),
            statements: Vec::new(),
            assigned_color: false,
            assigned_emission: false,
        }
    }

    fn parse_rule(&mut self) -> Result<String, Vec<MaterialDiagnostic>> {
        while !matches!(self.peek().kind, TokenKind::End) {
            if self.statements.len() >= MAX_STATEMENTS {
                return Err(self.error("Material rule exceeds the statement limit"));
            }
            self.parse_statement()?;
        }
        if !self.assigned_color || !self.assigned_emission {
            return Err(self.error("Rule must assign both color and emission"));
        }

        let mut function = String::from(
            "fn evaluate_material(time: f32, age: f32, stroke_u: f32, position: vec3<f32>) -> MaterialResult {\n    var color: vec3<f32> = vec3<f32>(0.0);\n    var emission: f32 = 0.0;\n",
        );
        for statement in &self.statements {
            function.push_str("    ");
            function.push_str(statement);
            function.push('\n');
        }
        function.push_str("    return MaterialResult(color, emission);\n}\n");
        Ok(function)
    }

    fn parse_statement(&mut self) -> Result<(), Vec<MaterialDiagnostic>> {
        if self.consume_identifier("let") {
            let (name, span) = self.take_identifier()?;
            if self.variables.contains_key(&name) {
                return Err(self.error_at("Variable is already defined", span));
            }
            self.expect_equal()?;
            let expression = self.parse_expression(0, 0)?;
            self.expect_semicolon()?;
            self.variables.insert(name.clone(), expression.value_type);
            self.statements
                .push(format!("let {name} = {};", expression.wgsl));
            return Ok(());
        }

        let (name, span) = self.take_identifier()?;
        if name != "color" && name != "emission" {
            return Err(self.error_at("Only color and emission may be assigned", span));
        }
        self.expect_equal()?;
        let expression = self.parse_expression(0, 0)?;
        let expected = if name == "color" {
            ValueType::Vec3
        } else {
            ValueType::Scalar
        };
        if expression.value_type != expected {
            return Err(self.error_at(&format!("{name} has the wrong type"), span));
        }
        self.expect_semicolon()?;
        if name == "color" {
            self.assigned_color = true;
        } else {
            self.assigned_emission = true;
        }
        self.statements
            .push(format!("{name} = {};", expression.wgsl));
        Ok(())
    }

    fn parse_expression(
        &mut self,
        minimum_precedence: u8,
        depth: usize,
    ) -> Result<TypedExpression, Vec<MaterialDiagnostic>> {
        if depth > MAX_EXPRESSION_DEPTH {
            return Err(self.error("Material expression is nested too deeply"));
        }
        let mut left = self.parse_prefix(depth + 1)?;
        while let Some((operator, precedence)) = self.peek_binary_operator() {
            if precedence < minimum_precedence {
                break;
            }
            self.index += 1;
            let right = self.parse_expression(precedence + 1, depth + 1)?;
            let value_type = binary_type(operator, left.value_type, right.value_type)
                .ok_or_else(|| self.error("Operator operands have incompatible types"))?;
            let operator = match operator {
                BinaryOperator::Add => "+",
                BinaryOperator::Subtract => "-",
                BinaryOperator::Multiply => "*",
                BinaryOperator::Divide => "/",
            };
            left = TypedExpression {
                value_type,
                wgsl: format!("({} {operator} {})", left.wgsl, right.wgsl),
            };
        }
        Ok(left)
    }

    fn parse_prefix(&mut self, depth: usize) -> Result<TypedExpression, Vec<MaterialDiagnostic>> {
        let token = self.advance();
        match token.kind {
            TokenKind::Number(value) => Ok(TypedExpression {
                value_type: ValueType::Scalar,
                wgsl: wgsl_number(value),
            }),
            TokenKind::Minus => {
                let expression = self.parse_expression(3, depth + 1)?;
                Ok(TypedExpression {
                    value_type: expression.value_type,
                    wgsl: format!("(-{})", expression.wgsl),
                })
            }
            TokenKind::Plus => self.parse_expression(3, depth + 1),
            TokenKind::LeftParen => {
                let expression = self.parse_expression(0, depth + 1)?;
                self.expect_right_paren()?;
                Ok(expression)
            }
            TokenKind::Identifier(name) if matches!(self.peek().kind, TokenKind::LeftParen) => {
                self.index += 1;
                self.parse_call(name, token.start, depth + 1)
            }
            TokenKind::Identifier(name) => {
                let Some(value_type) = self.variables.get(&name).copied() else {
                    return Err(self.error_at(&format!("Unknown symbol '{name}'"), token.start));
                };
                Ok(TypedExpression {
                    value_type,
                    wgsl: name,
                })
            }
            _ => Err(self.error_at("Expected a material expression", token.start)),
        }
    }

    fn parse_call(
        &mut self,
        name: String,
        start: usize,
        depth: usize,
    ) -> Result<TypedExpression, Vec<MaterialDiagnostic>> {
        let mut arguments = Vec::new();
        if !matches!(self.peek().kind, TokenKind::RightParen) {
            loop {
                arguments.push(self.parse_expression(0, depth + 1)?);
                if !matches!(self.peek().kind, TokenKind::Comma) {
                    break;
                }
                self.index += 1;
            }
        }
        self.expect_right_paren()?;
        let value_type = match name.as_str() {
            "vec3"
                if arguments.len() == 3
                    && arguments
                        .iter()
                        .all(|arg| arg.value_type == ValueType::Scalar) =>
            {
                ValueType::Vec3
            }
            "abs" | "fract"
                if arguments.len() == 1 && arguments[0].value_type == ValueType::Scalar =>
            {
                ValueType::Scalar
            }
            "smoothstep"
                if arguments.len() == 3
                    && arguments
                        .iter()
                        .all(|arg| arg.value_type == ValueType::Scalar) =>
            {
                ValueType::Scalar
            }
            "mix"
                if arguments.len() == 3
                    && arguments[0].value_type == ValueType::Vec3
                    && arguments[1].value_type == ValueType::Vec3
                    && arguments[2].value_type == ValueType::Scalar =>
            {
                ValueType::Vec3
            }
            "vec3" | "abs" | "fract" | "smoothstep" | "mix" => {
                return Err(self.error_at("Function arguments have incompatible types", start))
            }
            _ => return Err(self.error_at(&format!("Function '{name}' is not allowed"), start)),
        };
        let arguments = arguments
            .into_iter()
            .map(|argument| argument.wgsl)
            .collect::<Vec<_>>()
            .join(", ");
        let function = if name == "vec3" {
            "vec3<f32>".to_string()
        } else {
            name
        };
        Ok(TypedExpression {
            value_type,
            wgsl: format!("{function}({arguments})"),
        })
    }

    fn peek_binary_operator(&self) -> Option<(BinaryOperator, u8)> {
        match self.peek().kind {
            TokenKind::Plus => Some((BinaryOperator::Add, 1)),
            TokenKind::Minus => Some((BinaryOperator::Subtract, 1)),
            TokenKind::Star => Some((BinaryOperator::Multiply, 2)),
            TokenKind::Slash => Some((BinaryOperator::Divide, 2)),
            _ => None,
        }
    }

    fn consume_identifier(&mut self, expected: &str) -> bool {
        if matches!(&self.peek().kind, TokenKind::Identifier(value) if value == expected) {
            self.index += 1;
            true
        } else {
            false
        }
    }

    fn take_identifier(&mut self) -> Result<(String, usize), Vec<MaterialDiagnostic>> {
        let token = self.advance();
        match token.kind {
            TokenKind::Identifier(name) => Ok((name, token.start)),
            _ => Err(self.error_at("Expected an identifier", token.start)),
        }
    }

    fn expect_equal(&mut self) -> Result<(), Vec<MaterialDiagnostic>> {
        self.expect_token(|kind| matches!(kind, TokenKind::Equal), "Expected '='")
    }

    fn expect_semicolon(&mut self) -> Result<(), Vec<MaterialDiagnostic>> {
        self.expect_token(
            |kind| matches!(kind, TokenKind::Semicolon),
            "Expected ';' after statement",
        )
    }

    fn expect_right_paren(&mut self) -> Result<(), Vec<MaterialDiagnostic>> {
        self.expect_token(|kind| matches!(kind, TokenKind::RightParen), "Expected ')'")
    }

    fn expect_token(
        &mut self,
        predicate: impl FnOnce(&TokenKind) -> bool,
        message: &str,
    ) -> Result<(), Vec<MaterialDiagnostic>> {
        if predicate(&self.peek().kind) {
            self.index += 1;
            Ok(())
        } else {
            Err(self.error(message))
        }
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.index]
    }

    fn advance(&mut self) -> Token {
        let token = self.tokens[self.index].clone();
        if !matches!(token.kind, TokenKind::End) {
            self.index += 1;
        }
        token
    }

    fn error(&self, message: &str) -> Vec<MaterialDiagnostic> {
        let token = self.peek();
        self.error_at(message, token.start)
    }

    fn error_at(&self, message: &str, position: usize) -> Vec<MaterialDiagnostic> {
        vec![MaterialDiagnostic {
            message: message.to_string(),
            start: position,
            end: self
                .tokens
                .get(self.index)
                .map_or(position, |token| token.end),
        }]
    }
}

#[derive(Clone, Copy)]
enum BinaryOperator {
    Add,
    Subtract,
    Multiply,
    Divide,
}

fn binary_type(operator: BinaryOperator, left: ValueType, right: ValueType) -> Option<ValueType> {
    match operator {
        BinaryOperator::Add | BinaryOperator::Subtract if left == right => Some(left),
        BinaryOperator::Multiply if left == right => Some(left),
        BinaryOperator::Multiply if left == ValueType::Scalar || right == ValueType::Scalar => {
            Some(ValueType::Vec3)
        }
        BinaryOperator::Divide if left == right => Some(left),
        BinaryOperator::Divide if left == ValueType::Vec3 && right == ValueType::Scalar => {
            Some(ValueType::Vec3)
        }
        _ => None,
    }
}

fn wgsl_number(value: f32) -> String {
    let value = value.to_string();
    if value.contains('.') || value.contains('e') {
        value
    } else {
        format!("{value}.0")
    }
}
