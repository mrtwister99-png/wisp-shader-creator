struct Camera {
    view_projection: mat4x4<f32>,
    time: vec4<f32>,
};

struct MaterialResult {
    color: vec3<f32>,
    emission: f32,
};

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) age: f32,
    @location(2) stroke_u: f32,
    @location(3) color: vec4<f32>,
    @location(4) material_id: f32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) position: vec3<f32>,
    @location(1) age: f32,
    @location(2) stroke_u: f32,
    @location(3) color: vec4<f32>,
    @location(4) material_id: f32,
};

@group(0) @binding(0)
var<uniform> camera: Camera;

// MATERIAL_FUNCTIONS
// MATERIAL_DISPATCH

@vertex
fn vertex_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.clip_position = camera.view_projection * vec4<f32>(input.position, 1.0);
    output.position = input.position;
    output.age = input.age;
    output.stroke_u = input.stroke_u;
    output.color = input.color;
    output.material_id = input.material_id;
    return output;
}

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    if input.material_id < 0.0 {
        return input.color;
    }
    let result = evaluate_material_dispatch(
        u32(input.material_id),
        camera.time.x,
        input.age,
        input.stroke_u,
        input.position,
    );
    return vec4<f32>(result.color * result.emission, input.color.a);
}
