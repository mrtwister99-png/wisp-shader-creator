use crate::{timeline::SceneState, viewport::Camera};
use egui_wgpu::{Renderer as EguiRenderer, ScreenDescriptor};
use glam::Vec3;
use std::borrow::Cow;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::{dpi::PhysicalSize, window::Window};

const VIEWPORT_BACKGROUND_SRGB: [u8; 3] = [222, 222, 222];
const GRID_EXTENT: i32 = 8;
const CIRCLE_SEGMENTS: usize = 24;
const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::{compile_source, evaluate, Movement, Point};

    #[test]
    fn scene_mesh_contains_grid_and_filters_hidden_layers() {
        let timeline = compile_source(
            "LAYER ink\nBEGIN_STROKE line MATERIAL cyan\nFORWARD 2 OVER 1\nEND_STROKE\nWAIT 1",
        )
        .unwrap();
        let state = evaluate(&timeline, timeline.scene_end());
        let camera = Camera::default();
        let visible = build_scene_vertices(&state, &camera, &[]);
        let hidden = build_scene_vertices(&state, &camera, &["ink".to_string()]);

        assert!(visible.len() > 204);
        assert_eq!(visible.len() - hidden.len(), 12);
    }

    #[test]
    fn scene_mesh_omits_materialless_points() {
        let state = SceneState {
            wisp: Vec3::ZERO,
            points: vec![Point {
                name: "hidden".to_string(),
                layer: "default".to_string(),
                material: String::new(),
                position: Vec3::splat(4.0),
                birth: 0.0,
            }],
            strokes: Vec::new(),
            active_movement: None,
        };
        let vertices = build_scene_vertices(&state, &Camera::default(), &[]);

        assert_eq!(vertices.len(), 204 + 216);
    }

    #[test]
    fn active_movement_highlight_stops_at_the_current_wisp_position() {
        let mut scene = SceneState {
            wisp: Vec3::new(1.0, 0.0, 0.0),
            points: Vec::new(),
            strokes: Vec::new(),
            active_movement: Some(Movement {
                start: 0.0,
                end: 1.0,
                from: Vec3::ZERO,
                to: Vec3::new(4.0, 0.0, 0.0),
            }),
        };
        let camera = Camera::default();
        let vertices = build_scene_vertices(&scene, &camera, &[]);
        let movement_vertices: Vec<_> = vertices
            .iter()
            .filter(|vertex| vertex[3..7] == [0.093, 0.497, 0.922, 0.55])
            .collect();

        assert_eq!(movement_vertices.len(), 6);
        assert!(movement_vertices
            .iter()
            .all(|vertex| vertex[0] >= -0.01 && vertex[0] <= 1.01));

        scene.active_movement = None;
        let without_movement = build_scene_vertices(&scene, &camera, &[]);
        assert_eq!(vertices.len() - without_movement.len(), 6);
    }

    #[test]
    fn viewport_scissor_clips_scaled_bounds_to_the_surface() {
        let rect = egui::Rect::from_min_max(egui::pos2(5.0, 10.0), egui::pos2(45.0, 50.0));

        assert_eq!(viewport_scissor(rect, 2.0, 60, 70), Some((10, 20, 50, 50)));
    }
}

pub fn viewport_clear_color(format: wgpu::TextureFormat) -> wgpu::Color {
    let channels = VIEWPORT_BACKGROUND_SRGB.map(|channel| {
        let srgb = channel as f64 / 255.0;
        if format.is_srgb() {
            if srgb <= 0.04045 {
                srgb / 12.92
            } else {
                ((srgb + 0.055) / 1.055).powf(2.4)
            }
        } else {
            srgb
        }
    });

    wgpu::Color {
        r: channels[0],
        g: channels[1],
        b: channels[2],
        a: 1.0,
    }
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    egui_renderer: EguiRenderer,
    scene_pipeline: wgpu::RenderPipeline,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
}

impl Renderer {
    pub fn new(window: Arc<Window>) -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });
        let surface = instance
            .create_surface(window.clone())
            .map_err(|error| format!("Could not create WGPU surface: {error}"))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .ok_or_else(|| "No compatible WGPU adapter was found".to_string())?;
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("Wisp device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
            },
            None,
        ))
        .map_err(|error| format!("Could not create WGPU device: {error}"))?;
        let capabilities = surface.get_capabilities(&adapter);
        let surface_format = capabilities
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::is_srgb)
            .or_else(|| capabilities.formats.first().copied())
            .ok_or_else(|| "WGPU surface reports no supported color formats".to_string())?;
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: capabilities.alpha_modes[0],
            view_formats: Vec::new(),
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let egui_renderer = EguiRenderer::new(&device, surface_format, None, 1);
        let camera_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Wisp camera bind group layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
        let camera = Camera::default();
        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Wisp camera uniform"),
            contents: bytemuck::cast_slice(
                &camera.view_projection(1.0, glam::Vec2::ONE).to_cols_array(),
            ),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Wisp camera bind group"),
            layout: &camera_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Wisp scene shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("../shaders/scene.wgsl"))),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Wisp scene pipeline layout"),
            bind_group_layouts: &[&camera_bind_group_layout],
            push_constant_ranges: &[],
        });
        let scene_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Wisp 3D scene pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vertex_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<[f32; 7]>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &VERTEX_ATTRIBUTES,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fragment_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        Ok(Self {
            surface,
            device,
            queue,
            config,
            egui_renderer,
            scene_pipeline,
            camera_buffer,
            camera_bind_group,
        })
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
    }

    pub fn render(
        &mut self,
        paint_jobs: &[egui::ClippedPrimitive],
        textures_delta: &egui::TexturesDelta,
        pixels_per_point: f32,
        scene: &SceneState,
        camera: &Camera,
        viewport: egui::Rect,
        hidden_layers: &[String],
    ) -> Result<(), wgpu::SurfaceError> {
        for (id, image_delta) in &textures_delta.set {
            self.egui_renderer
                .update_texture(&self.device, &self.queue, *id, image_delta);
        }
        for id in &textures_delta.free {
            self.egui_renderer.free_texture(id);
        }

        let frame = self.surface.get_current_texture()?;
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Wisp encoder"),
            });
        let viewport_bounds = viewport_scissor(
            viewport,
            pixels_per_point,
            self.config.width,
            self.config.height,
        );
        {
            let _clear_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Viewport clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(viewport_clear_color(self.config.format)),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
        }
        if let Some((x, y, width, height)) = viewport_bounds {
            let aspect_ratio = width as f32 / height as f32;
            let matrix = camera
                .view_projection(aspect_ratio, glam::Vec2::new(width as f32, height as f32))
                .to_cols_array();
            self.queue
                .write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&matrix));
            let vertices = build_scene_vertices(scene, camera, hidden_layers);
            if !vertices.is_empty() {
                let vertex_buffer =
                    self.device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("Wisp scene vertices"),
                            contents: bytemuck::cast_slice(&vertices),
                            usage: wgpu::BufferUsages::VERTEX,
                        });
                let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Wisp 3D scene"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                render_pass.set_viewport(x as f32, y as f32, width as f32, height as f32, 0.0, 1.0);
                render_pass.set_scissor_rect(x, y, width, height);
                render_pass.set_pipeline(&self.scene_pipeline);
                render_pass.set_bind_group(0, &self.camera_bind_group, &[]);
                render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                render_pass.draw(0..vertices.len() as u32, 0..1);
            }
        }

        let screen = ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point,
        };
        self.egui_renderer.update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            paint_jobs,
            &screen,
        );
        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Egui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            self.egui_renderer
                .render(&mut render_pass, paint_jobs, &screen);
        }
        self.queue.submit(Some(encoder.finish()));
        frame.present();
        Ok(())
    }
}

fn viewport_scissor(
    rect: egui::Rect,
    pixels_per_point: f32,
    surface_width: u32,
    surface_height: u32,
) -> Option<(u32, u32, u32, u32)> {
    let scale = pixels_per_point.max(0.01);
    let left = (rect.left() * scale)
        .floor()
        .clamp(0.0, surface_width as f32) as u32;
    let top = (rect.top() * scale)
        .floor()
        .clamp(0.0, surface_height as f32) as u32;
    let right = (rect.right() * scale)
        .ceil()
        .clamp(0.0, surface_width as f32) as u32;
    let bottom = (rect.bottom() * scale)
        .ceil()
        .clamp(0.0, surface_height as f32) as u32;
    (right > left && bottom > top).then_some((left, top, right - left, bottom - top))
}

fn build_scene_vertices(
    scene: &SceneState,
    camera: &Camera,
    hidden_layers: &[String],
) -> Vec<[f32; 7]> {
    let mut vertices = Vec::new();
    let grid_color = [0.54, 0.54, 0.54, 1.0];
    for offset in -GRID_EXTENT..=GRID_EXTENT {
        let value = offset as f32;
        append_segment(
            &mut vertices,
            Vec3::new(value, -(GRID_EXTENT as f32), 0.0),
            Vec3::new(value, GRID_EXTENT as f32, 0.0),
            0.012,
            grid_color,
            camera,
        );
        append_segment(
            &mut vertices,
            Vec3::new(-(GRID_EXTENT as f32), value, 0.0),
            Vec3::new(GRID_EXTENT as f32, value, 0.0),
            0.012,
            grid_color,
            camera,
        );
    }

    for stroke in &scene.strokes {
        if hidden_layers.iter().any(|layer| layer == &stroke.layer) {
            continue;
        }
        let material = material_color(&stroke.material);
        for pair in stroke.vertices.windows(2) {
            append_segment(
                &mut vertices,
                pair[0].position,
                pair[1].position,
                0.12,
                [0.18, 0.0, 0.0, 0.65],
                camera,
            );
            append_segment(
                &mut vertices,
                pair[0].position,
                pair[1].position,
                0.07,
                material,
                camera,
            );
        }
    }

    if let Some(movement) = &scene.active_movement {
        append_segment(
            &mut vertices,
            movement.from,
            scene.wisp,
            0.045,
            [0.093, 0.497, 0.922, 0.55],
            camera,
        );
    }

    for point in &scene.points {
        if point.material.is_empty() || hidden_layers.iter().any(|layer| layer == &point.layer) {
            continue;
        }
        append_circle(
            &mut vertices,
            point.position,
            0.24,
            [0.94, 0.94, 0.94, 1.0],
            camera,
        );
        append_circle(
            &mut vertices,
            point.position,
            0.20,
            [0.18, 0.0, 0.0, 1.0],
            camera,
        );
        append_circle(
            &mut vertices,
            point.position,
            0.14,
            material_color(&point.material),
            camera,
        );
    }

    append_circle(
        &mut vertices,
        scene.wisp,
        0.29,
        [0.093, 0.497, 0.922, 0.24],
        camera,
    );
    append_circle(
        &mut vertices,
        scene.wisp,
        0.22,
        [0.18, 0.0, 0.0, 1.0],
        camera,
    );
    append_circle(
        &mut vertices,
        scene.wisp,
        0.15,
        [0.093, 0.497, 0.922, 1.0],
        camera,
    );
    vertices
}

fn append_segment(
    vertices: &mut Vec<[f32; 7]>,
    start: Vec3,
    end: Vec3,
    half_width: f32,
    color: [f32; 4],
    camera: &Camera,
) {
    let direction = (end - start).normalize_or_zero();
    if direction == Vec3::ZERO {
        return;
    }
    let side = direction.cross(camera.view_direction()).normalize_or_zero();
    let side = if side == Vec3::ZERO {
        camera.right()
    } else {
        side
    } * half_width;
    append_triangle(vertices, start - side, start + side, end - side, color);
    append_triangle(vertices, end - side, start + side, end + side, color);
}

fn append_circle(
    vertices: &mut Vec<[f32; 7]>,
    center: Vec3,
    radius: f32,
    color: [f32; 4],
    camera: &Camera,
) {
    let right = camera.right();
    let up = camera.up();
    for segment in 0..CIRCLE_SEGMENTS {
        let first = std::f32::consts::TAU * segment as f32 / CIRCLE_SEGMENTS as f32;
        let second = std::f32::consts::TAU * (segment + 1) as f32 / CIRCLE_SEGMENTS as f32;
        let a = center + radius * (first.cos() * right + first.sin() * up);
        let b = center + radius * (second.cos() * right + second.sin() * up);
        append_triangle(vertices, center, a, b, color);
    }
}

fn append_triangle(vertices: &mut Vec<[f32; 7]>, a: Vec3, b: Vec3, c: Vec3, color: [f32; 4]) {
    for position in [a, b, c] {
        vertices.push([
            position.x, position.y, position.z, color[0], color[1], color[2], color[3],
        ]);
    }
}

fn material_color(name: &str) -> [f32; 4] {
    let color = match name {
        "pink" => [255, 20, 140],
        "pulse" => [245, 30, 185],
        _ => [20, 175, 230],
    };
    [
        srgb_to_linear(color[0]),
        srgb_to_linear(color[1]),
        srgb_to_linear(color[2]),
        1.0,
    ]
}

fn srgb_to_linear(channel: u8) -> f32 {
    let srgb = channel as f32 / 255.0;
    if srgb <= 0.04045 {
        srgb / 12.92
    } else {
        ((srgb + 0.055) / 1.055).powf(2.4)
    }
}
