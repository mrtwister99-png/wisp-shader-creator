use crate::viewport::{
    MAX_CAMERA_DISTANCE, MAX_CAMERA_PAN, MAX_CAMERA_PITCH, MAX_CAMERA_TARGET, MIN_CAMERA_DISTANCE,
    MIN_CAMERA_PITCH,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub source: String,
    pub materials: Vec<crate::material::MaterialRule>,
    pub layer_visibility: Vec<LayerVisibility>,
    #[serde(default)]
    pub camera: CameraSettings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CameraSettings {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: [f32; 3],
    pub pan: [f32; 2],
}

impl Default for CameraSettings {
    fn default() -> Self {
        Self {
            yaw: -0.75,
            pitch: 0.55,
            distance: 16.0,
            target: [0.0; 3],
            pan: [0.0; 2],
        }
    }
}

impl CameraSettings {
    pub fn validate(&self) -> Result<(), String> {
        let values = [
            self.yaw,
            self.pitch,
            self.distance,
            self.target[0],
            self.target[1],
            self.target[2],
            self.pan[0],
            self.pan[1],
        ];
        if values.iter().any(|value| !value.is_finite()) {
            return Err("Project camera settings contain a non-finite value".to_string());
        }
        if !(-std::f32::consts::PI..=std::f32::consts::PI).contains(&self.yaw) {
            return Err("Project camera yaw is outside the supported range".to_string());
        }
        if !(MIN_CAMERA_PITCH..=MAX_CAMERA_PITCH).contains(&self.pitch) {
            return Err("Project camera pitch is outside the supported range".to_string());
        }
        if !(MIN_CAMERA_DISTANCE..=MAX_CAMERA_DISTANCE).contains(&self.distance) {
            return Err("Project camera distance is outside the supported range".to_string());
        }
        if self
            .target
            .iter()
            .any(|value| value.abs() > MAX_CAMERA_TARGET)
        {
            return Err("Project camera target is outside the supported range".to_string());
        }
        if self.pan.iter().any(|value| value.abs() > MAX_CAMERA_PAN) {
            return Err("Project camera pan is outside the supported range".to_string());
        }
        Ok(())
    }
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

pub fn remove_source_command(source: &str, line_index: usize) -> Result<String, String> {
    let has_trailing_newline = source.ends_with('\n');
    let mut lines: Vec<String> = source.lines().map(str::to_owned).collect();
    let Some(line) = lines.get(line_index) else {
        return Err("Tile position is outside the source".to_string());
    };
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
        return Err("Only command tiles can be deleted".to_string());
    }
    lines.remove(line_index);
    let mut source = lines.join("\n");
    if has_trailing_newline && !source.is_empty() {
        source.push('\n');
    }
    Ok(source)
}

/// The flat assembly the demo effect is cut from. `SPIRAL_AND_SPARK_EFFECT` is
/// exactly what `effect::create_effect` makes of it plus one more placement.
pub const SPIRAL_AND_SPARK_FLIGHTS: &str = r#"LAYER spirala
FLIGHT spirala AT 0 LAYER spirala {
    POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0
    BEGIN_STROKE vlakno MATERIAL cyan
    REPEAT 24 {
        FORWARD 0.25 OVER 0.1
        YAW 15
        PITCH 2
    }
    END_STROKE
}

FLIGHT jiskra AT 0.8 LAYER jiskry {
    POSE 0 0 1 HEADING 0 1 0 RIGHT 1 0 0
    BEGIN_STROKE jiskra_tah MATERIAL pulse
    FORWARD 1 OVER 1
    END_STROKE
}
"#;

pub const SPIRAL_AND_SPARK_EFFECT: &str = r#"LAYER spirala
EFFECT kouzlo {
    FLIGHT spirala AT 0 LAYER spirala {
        POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0
        BEGIN_STROKE vlakno MATERIAL cyan
        REPEAT 24 {
            FORWARD 0.25 OVER 0.1
            YAW 15
            PITCH 2
        }
        END_STROKE
    }
    FLIGHT jiskra AT 0.8 LAYER jiskry {
        POSE 0 0 1 HEADING 0 1 0 RIGHT 1 0 0
        BEGIN_STROKE jiskra_tah MATERIAL pulse
        FORWARD 1 OVER 1
        END_STROKE
    }
}
PLACE kouzlo AT 0 POS 0 0 0 ROTATE 0
PLACE kouzlo AT 5.5 POS 5 0 1 ROTATE 90
"#;

impl Project {
    /// A new, empty project: no program, the standard materials, scene time
    /// zero, playback stopped and no layers.
    pub fn empty() -> Self {
        Self {
            version: 1,
            name: "Nový projekt".to_string(),
            source: String::new(),
            materials: crate::material::default_materials(),
            layer_visibility: Vec::new(),
            camera: CameraSettings::default(),
        }
    }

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
            camera: CameraSettings::default(),
        }
    }

    /// The assembled demo of the effect milestone: a spiral and a spark as two
    /// flights, joined into `kouzlo` and placed twice.
    pub fn spiral_and_spark_effect() -> Self {
        Self {
            version: 1,
            name: "Kouzlo · spirála a jiskra".to_string(),
            source: SPIRAL_AND_SPARK_EFFECT.to_string(),
            materials: crate::material::default_materials(),
            layer_visibility: vec![
                LayerVisibility {
                    name: "spirala".to_string(),
                    visible: true,
                },
                LayerVisibility {
                    name: "jiskry".to_string(),
                    visible: true,
                },
            ],
            camera: CameraSettings::default(),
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
            camera: CameraSettings::default(),
        }
    }
}
