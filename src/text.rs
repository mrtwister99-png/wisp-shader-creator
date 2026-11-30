//! Shared Czech user-facing text helpers.
//!
//! All new user-facing text is Czech. This module holds the small helpers that
//! more than one panel needs: Czech number formatting (decimal comma) and a
//! parser that accepts either a comma or a dot in editable numeric fields.

/// Formats a number for a Czech label, for example `1,50` or `-1,5`.
pub fn decimal(value: f32) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let mut text = format!("{value:.2}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        text = "0".to_string();
    }
    text.replace('.', ",")
}

/// Formats a duration in seconds for a Czech label, for example `2,00 s`.
pub fn seconds(value: f32) -> String {
    format!("{} s", decimal(value))
}

/// Formats a number for the DSL or JSON. These formats always use a dot.
pub fn source_number(value: f32) -> String {
    let mut text = format!("{value:.6}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        text = "0".to_string();
    }
    text
}

/// Reads a number typed by the user, accepting a decimal comma or a dot.
pub fn parse_number(text: &str) -> Option<f32> {
    let normalized = text.trim().replace(',', ".");
    let value: f32 = normalized.parse().ok()?;
    value.is_finite().then_some(value)
}

/// Editable numeric buffer for a value, using a decimal comma.
pub fn editable(value: f32) -> String {
    decimal(value)
}
