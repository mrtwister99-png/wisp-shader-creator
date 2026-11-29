// Implemented in the red-green cycle.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub source: String,
    pub materials: Vec<crate::material::MaterialRule>,
    pub layer_visibility: Vec<LayerVisibility>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MaterialRule {
    pub name: String,
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LayerVisibility {
    pub name: String,
    pub visible: bool,
}

pub fn reorder_source_command(
    source: &str,
    from_line: usize,
    to_line: usize,
) -> Result<String, String> {
    let has_trailing_newline = source.ends_with('\n');
    let mut lines: Vec<String> = source.lines().map(str::to_owned).collect();
    if from_line >= lines.len() || to_line >= lines.len() {
        return Err("Tile position is outside the source".to_string());
    }
    if from_line == to_line {
        return Ok(source.to_string());
    }
    if [from_line, to_line].iter().any(|&index| {
        let line = lines[index].trim();
        line.is_empty() || line.starts_with('#') || line.starts_with("//")
    }) {
        return Err("Tiles can only be moved onto command lines".to_string());
    }

    let command = lines.remove(from_line);
    lines.insert(to_line, command);
    let mut reordered = lines.join("\n");
    if has_trailing_newline {
        reordered.push('\n');
    }
    Ok(reordered)
}

impl Project {
    pub fn late_spark() -> Self {
        Self {
            version: 1,
            name: "The Late Spark".to_string(),
            source: r#"# Move down while changing a point left behind.
LAYER ink
GOTO 0 0 8
POINT origin MATERIAL cyan

BEGIN_STROKE ribbon MATERIAL cyan
DOWN 10 OVER 2
END_STROKE

# Drawing cursor is 2.0, so the event time is 0.5.
OFFSET -1.5 SET POINT origin MATERIAL pink

# This changes the existing ribbon, not the Wisp or the origin.
AT 1.5 SET STROKE ribbon MATERIAL pulse

WAIT 3
"#
            .to_string(),
            materials: crate::material::default_materials(),
            layer_visibility: vec![LayerVisibility {
                name: "ink".to_string(),
                visible: true,
            }],
        }
    }

    pub fn neon_helix() -> Self {
        Self {
            version: 1,
            name: "Neon Helix".to_string(),
            source: r#"LAYER helix
GOTO 0 0 0
PITCH 12
BEGIN_STROKE coil MATERIAL pulse
REPEAT 72 {
FORWARD 0.5 OVER 0.05
YAW 15
}
END_STROKE
WAIT 2
"#
            .to_string(),
            materials: crate::material::default_materials(),
            layer_visibility: vec![LayerVisibility {
                name: "helix".to_string(),
                visible: true,
            }],
        }
    }
}
