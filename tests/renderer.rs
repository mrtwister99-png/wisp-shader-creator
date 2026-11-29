use wgpu::TextureFormat;
use wisp_shader_creator::renderer::viewport_clear_color;

fn linear_to_srgb_byte(channel: f64) -> u8 {
    let encoded = if channel <= 0.003_130_8 {
        channel * 12.92
    } else {
        1.055 * channel.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round() as u8
}

#[test]
fn viewport_clear_color_displays_exact_light_gray_for_surface_formats() {
    let desired = 222;
    for format in [TextureFormat::Bgra8UnormSrgb, TextureFormat::Bgra8Unorm] {
        let clear = viewport_clear_color(format);
        let displayed = if format.is_srgb() {
            linear_to_srgb_byte(clear.r)
        } else {
            (clear.r * 255.0).round() as u8
        };
        assert_eq!(displayed, desired, "clear color for {format:?}");
        assert_eq!(clear.r, clear.g);
        assert_eq!(clear.r, clear.b);
        assert_eq!(clear.a, 1.0);
    }
}
