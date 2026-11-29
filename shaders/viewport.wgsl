// The app background and light viewport are kept in linear-friendly sRGB through WGPU clear.
@fragment
fn fragment_main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(222.0 / 255.0, 222.0 / 255.0, 222.0 / 255.0, 1.0);
}
