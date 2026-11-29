// Implemented in the red-green cycle.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MaterialRule {
    pub name: String,
    pub source: String,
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

pub fn compile_expression(source: &str) -> Result<String, String> {
    if source.len() > 16_384 {
        return Err("Material rule exceeds 16 KB".to_string());
    }
    let forbidden = [
        "for ", "while ", "discard", "texture", "return ", "#include",
    ];
    for token in forbidden {
        if source.contains(token) {
            return Err(format!("Forbidden material expression: '{token}'"));
        }
    }
    if !source.contains("color") || !source.contains("emission") {
        return Err("Rule must assign both color and emission".to_string());
    }
    let mut wgsl = String::from(
"fn evaluate_material(time: f32, age: f32, stroke_u: f32, position: vec3<f32>) -> MaterialResult {\n",
    );
    wgsl.push_str(source);
    wgsl.push_str("\nreturn MaterialResult(vec3<f32>(color), emission);\n}\n");
    Ok(wgsl)
}
