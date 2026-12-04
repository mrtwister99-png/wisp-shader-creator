use crate::{material::MaterialRegistry, timeline::SceneState, viewport::ViewBasis};
use egui_wgpu::{Renderer as EguiRenderer, ScreenDescriptor};
use glam::Vec3;
use std::sync::Arc;
use std::{borrow::Cow, collections::HashMap};
use wgpu::util::DeviceExt;
use winit::{dpi::PhysicalSize, window::Window};

const VIEWPORT_BACKGROUND_SRGB: [u8; 3] = [222, 222, 222];
const GRID_EXTENT: i32 = 8;
const CIRCLE_SEGMENTS: usize = 24;
const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32, 2 => Float32, 3 => Float32x4, 4 => Float32
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::default_materials;
    use crate::timeline::{compile_source, evaluate, Movement, Point};
    use crate::viewport::Camera;

    #[test]
    fn scene_mesh_contains_grid_and_filters_hidden_layers() {
        let timeline = compile_source(
            "LAYER ink\nBEGIN_STROKE line MATERIAL cyan\nFORWARD 2 OVER 1\nEND_STROKE\nWAIT 1",
        )
        .unwrap();
        let state = evaluate(&timeline, timeline.scene_end());
        let camera = Camera::default();
        let view = ViewBasis::from_camera(&camera);
        let materials = MaterialRegistry::default();
        let visible = build_scene_vertices(&state, &view, &[], &materials, 0.0, true);
        let hidden =
            build_scene_vertices(&state, &view, &["ink".to_string()], &materials, 0.0, true);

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
                order: 1,
                scope: 0,
            }],
            strokes: Vec::new(),
            active_movement: None,
        };
        let camera = Camera::default();
        let vertices = build_scene_vertices(
            &state,
            &ViewBasis::from_camera(&camera),
            &[],
            &MaterialRegistry::default(),
            0.0,
            true,
        );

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
                span: crate::dsl::SourceSpan {
                    start: 0,
                    end: 0,
                    line: 1,
                    column: 1,
                },
            }),
        };
        let camera = Camera::default();
        let view = ViewBasis::from_camera(&camera);
        let materials = MaterialRegistry::default();
        let vertices = build_scene_vertices(&scene, &view, &[], &materials, 0.5, true);
        let movement_vertices: Vec<_> = vertices
            .iter()
            .filter(|vertex| vertex[5..9] == [0.093, 0.497, 0.922, 0.55])
            .collect();

        assert_eq!(movement_vertices.len(), 6);
        assert!(movement_vertices
            .iter()
            .all(|vertex| vertex[0] >= -0.01 && vertex[0] <= 1.01));

        scene.active_movement = None;
        let without_movement = build_scene_vertices(&scene, &view, &[], &materials, 0.5, true);
        assert_eq!(vertices.len() - without_movement.len(), 6);
    }

    #[test]
    fn viewport_scissor_clips_scaled_bounds_to_the_surface() {
        let rect = egui::Rect::from_min_max(egui::pos2(5.0, 10.0), egui::pos2(45.0, 50.0));

        assert_eq!(viewport_scissor(rect, 2.0, 60, 70), Some((10, 20, 50, 50)));
    }

    #[test]
    fn generated_scene_shader_validates_with_default_material_rules() {
        let materials = MaterialRegistry::from_rules(&default_materials()).unwrap();
        let source = compose_scene_shader(&materials);

        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(&source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
        assert!(source.contains("camera.time.x"));
        assert!(source.contains("input.stroke_u"));
        assert!(source.contains("input.position"));
    }

    #[test]
    fn material_vertices_carry_birth_age_and_stroke_arc_coordinates() {
        let materials = MaterialRegistry::from_rules(&default_materials()).unwrap();
        let timeline = compile_source(
            "POINT origin MATERIAL cyan\nBEGIN_STROKE line MATERIAL pulse\nFORWARD 10 OVER 2\nEND_STROKE\nWAIT 1",
        )
        .unwrap();
        let state = evaluate(&timeline, 2.0);
        let camera = Camera::default();
        let vertices = build_scene_vertices(
            &state,
            &ViewBasis::from_camera(&camera),
            &[],
            &materials,
            2.0,
            true,
        );

        assert!(vertices.iter().any(|vertex| {
            vertex[9] == 0.0 && (vertex[3] - 2.0).abs() < 0.0001 && vertex[4] == 0.0
        }));
        assert!(vertices.iter().any(|vertex| {
            vertex[9] == 2.0 && vertex[3].abs() < 0.0001 && (vertex[4] - 1.0).abs() < 0.0001
        }));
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
    scene_pipeline_layout: wgpu::PipelineLayout,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    active_materials: MaterialRegistry,
    material_signature: String,
    failed_material_signature: Option<String>,
}

impl Renderer {
    pub fn new(window: Arc<Window>, materials: &MaterialRegistry) -> Result<Self, String> {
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
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Wisp camera uniform"),
            contents: bytemuck::cast_slice(&[0.0_f32; 20]),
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Wisp scene pipeline layout"),
            bind_group_layouts: &[&camera_bind_group_layout],
            push_constant_ranges: &[],
        });
        let material_signature = materials.signature();
        let shader_source = compose_scene_shader(materials);
        let scene_pipeline =
            create_scene_pipeline(&device, &pipeline_layout, surface_format, &shader_source)?;

        Ok(Self {
            surface,
            device,
            queue,
            config,
            egui_renderer,
            scene_pipeline,
            scene_pipeline_layout: pipeline_layout,
            camera_buffer,
            camera_bind_group,
            active_materials: materials.clone(),
            material_signature,
            failed_material_signature: None,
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
        scene_time: f32,
        view_basis: &ViewBasis,
        viewport: egui::Rect,
        hidden_layers: &[String],
        materials: &MaterialRegistry,
        show_wisp: bool,
    ) -> Result<(), wgpu::SurfaceError> {
        let requested_signature = materials.signature();
        if requested_signature != self.material_signature
            && self.failed_material_signature.as_ref() != Some(&requested_signature)
        {
            let shader_source = compose_scene_shader(materials);
            match create_scene_pipeline(
                &self.device,
                &self.scene_pipeline_layout,
                self.config.format,
                &shader_source,
            ) {
                Ok(pipeline) => {
                    self.scene_pipeline = pipeline;
                    self.active_materials = materials.clone();
                    self.material_signature = requested_signature;
                    self.failed_material_signature = None;
                }
                Err(error) => {
                    eprintln!("Material pipeline was not updated: {error}");
                    self.failed_material_signature = Some(requested_signature);
                }
            }
        }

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
            let matrix = view_basis
                .view_projection(aspect_ratio, glam::Vec2::new(width as f32, height as f32))
                .to_cols_array();
            let mut camera_uniform = [0.0_f32; 20];
            camera_uniform[..16].copy_from_slice(&matrix);
            camera_uniform[16] = scene_time;
            self.queue.write_buffer(
                &self.camera_buffer,
                0,
                bytemuck::cast_slice(&camera_uniform),
            );
            let vertices = build_scene_vertices(
                scene,
                view_basis,
                hidden_layers,
                &self.active_materials,
                scene_time,
                show_wisp,
            );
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
    view: &ViewBasis,
    hidden_layers: &[String],
    materials: &MaterialRegistry,
    scene_time: f32,
    show_wisp: bool,
) -> Vec<[f32; 10]> {
    let mut vertices = Vec::new();
    let material_ids: HashMap<&str, f32> = materials
        .iter()
        .enumerate()
        .map(|(index, (name, _))| (name, index as f32))
        .collect();
    let grid_color = [0.54, 0.54, 0.54, 1.0];
    for offset in -GRID_EXTENT..=GRID_EXTENT {
        let value = offset as f32;
        append_segment(
            &mut vertices,
            Vec3::new(value, -(GRID_EXTENT as f32), 0.0),
            Vec3::new(value, GRID_EXTENT as f32, 0.0),
            0.012,
            grid_color,
            view,
            0.0,
            0.0,
            -1.0,
        );
        append_segment(
            &mut vertices,
            Vec3::new(-(GRID_EXTENT as f32), value, 0.0),
            Vec3::new(GRID_EXTENT as f32, value, 0.0),
            0.012,
            grid_color,
            view,
            0.0,
            0.0,
            -1.0,
        );
    }

    for stroke in &scene.strokes {
        if hidden_layers.iter().any(|layer| layer == &stroke.layer) {
            continue;
        }
        let material_id = material_ids
            .get(stroke.material.as_str())
            .copied()
            .unwrap_or(-1.0);
        let color = material_color(&stroke.material);
        for pair in stroke.vertices.windows(2) {
            append_segment(
                &mut vertices,
                pair[0].position,
                pair[1].position,
                0.12,
                [0.18, 0.0, 0.0, 0.65],
                view,
                0.0,
                0.0,
                -1.0,
            );
            append_segment_with_inputs(
                &mut vertices,
                pair[0].position,
                pair[1].position,
                0.07,
                color,
                view,
                (scene_time - pair[0].birth).max(0.0),
                (scene_time - pair[1].birth).max(0.0),
                pair[0].stroke_u,
                pair[1].stroke_u,
                material_id,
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
            view,
            0.0,
            0.0,
            -1.0,
        );
    }

    for point in &scene.points {
        if point.material.is_empty() || hidden_layers.iter().any(|layer| layer == &point.layer) {
            continue;
        }
        let material_id = material_ids
            .get(point.material.as_str())
            .copied()
            .unwrap_or(-1.0);
        // Outer ring in the point's actual material color. The Wisp can stand
        // exactly on the point, so the ring keeps the material readable
        // around it without moving either object.
        append_circle_with_inputs(
            &mut vertices,
            point.position,
            0.34,
            material_color(&point.material),
            view,
            (scene_time - point.birth).max(0.0),
            0.0,
            material_id,
        );
        append_circle(
            &mut vertices,
            point.position,
            0.24,
            [0.94, 0.94, 0.94, 1.0],
            view,
            0.0,
            0.0,
            -1.0,
        );
        append_circle(
            &mut vertices,
            point.position,
            0.20,
            [0.18, 0.0, 0.0, 1.0],
            view,
            0.0,
            0.0,
            -1.0,
        );
        append_circle_with_inputs(
            &mut vertices,
            point.position,
            0.14,
            material_color(&point.material),
            view,
            (scene_time - point.birth).max(0.0),
            0.0,
            material_id,
        );
    }

    // In first person the camera sits inside the Wisp, so its own opaque
    // marker is omitted instead of obstructing the view.
    if show_wisp {
        append_circle(
            &mut vertices,
            scene.wisp,
            0.29,
            [0.093, 0.497, 0.922, 0.24],
            view,
            0.0,
            0.0,
            -1.0,
        );
        append_circle(
            &mut vertices,
            scene.wisp,
            0.22,
            [0.18, 0.0, 0.0, 1.0],
            view,
            0.0,
            0.0,
            -1.0,
        );
        append_circle(
            &mut vertices,
            scene.wisp,
            0.15,
            [0.093, 0.497, 0.922, 1.0],
            view,
            0.0,
            0.0,
            -1.0,
        );
    }
    vertices
}

fn append_segment(
    vertices: &mut Vec<[f32; 10]>,
    start: Vec3,
    end: Vec3,
    half_width: f32,
    color: [f32; 4],
    view: &ViewBasis,
    age: f32,
    stroke_u: f32,
    material_id: f32,
) {
    append_segment_with_inputs(
        vertices,
        start,
        end,
        half_width,
        color,
        view,
        age,
        age,
        stroke_u,
        stroke_u,
        material_id,
    );
}

fn append_segment_with_inputs(
    vertices: &mut Vec<[f32; 10]>,
    start: Vec3,
    end: Vec3,
    half_width: f32,
    color: [f32; 4],
    view: &ViewBasis,
    start_age: f32,
    end_age: f32,
    start_u: f32,
    end_u: f32,
    material_id: f32,
) {
    let direction = (end - start).normalize_or_zero();
    if direction == Vec3::ZERO {
        return;
    }
    let side = direction.cross(view.view_direction()).normalize_or_zero();
    let side = if side == Vec3::ZERO { view.right } else { side } * half_width;
    append_triangle(
        vertices,
        [start - side, start + side, end - side],
        color,
        [start_age, start_age, end_age],
        [start_u, start_u, end_u],
        material_id,
    );
    append_triangle(
        vertices,
        [end - side, start + side, end + side],
        color,
        [end_age, start_age, end_age],
        [end_u, start_u, end_u],
        material_id,
    );
}

fn append_circle(
    vertices: &mut Vec<[f32; 10]>,
    center: Vec3,
    radius: f32,
    color: [f32; 4],
    view: &ViewBasis,
    age: f32,
    stroke_u: f32,
    material_id: f32,
) {
    append_circle_with_inputs(
        vertices,
        center,
        radius,
        color,
        view,
        age,
        stroke_u,
        material_id,
    );
}

fn append_circle_with_inputs(
    vertices: &mut Vec<[f32; 10]>,
    center: Vec3,
    radius: f32,
    color: [f32; 4],
    view: &ViewBasis,
    age: f32,
    stroke_u: f32,
    material_id: f32,
) {
    let right = view.right;
    let up = view.up;
    for segment in 0..CIRCLE_SEGMENTS {
        let first = std::f32::consts::TAU * segment as f32 / CIRCLE_SEGMENTS as f32;
        let second = std::f32::consts::TAU * (segment + 1) as f32 / CIRCLE_SEGMENTS as f32;
        let a = center + radius * (first.cos() * right + first.sin() * up);
        let b = center + radius * (second.cos() * right + second.sin() * up);
        append_triangle(
            vertices,
            [center, a, b],
            color,
            [age; 3],
            [stroke_u; 3],
            material_id,
        );
    }
}

fn append_triangle(
    vertices: &mut Vec<[f32; 10]>,
    positions: [Vec3; 3],
    color: [f32; 4],
    ages: [f32; 3],
    stroke_us: [f32; 3],
    material_id: f32,
) {
    for index in 0..3 {
        let position = positions[index];
        vertices.push([
            position.x,
            position.y,
            position.z,
            ages[index],
            stroke_us[index],
            color[0],
            color[1],
            color[2],
            color[3],
            material_id,
        ]);
    }
}

fn compose_scene_shader(materials: &MaterialRegistry) -> String {
    let mut functions = String::new();
    let mut cases = String::new();
    for (index, (_, material)) in materials.iter().enumerate() {
        let function_name = format!("evaluate_material_{index}");
        let function = material.wgsl_source.replacen(
            "fn evaluate_material(",
            &format!("fn {function_name}("),
            1,
        );
        functions.push_str(&function);
        cases.push_str(&format!(
            "        case {index}u: {{ return {function_name}(time, age, stroke_u, position); }}\n"
        ));
    }
    let dispatch = format!(
        "fn evaluate_material_dispatch(material_id: u32, time: f32, age: f32, stroke_u: f32, position: vec3<f32>) -> MaterialResult {{\n    switch material_id {{\n{cases}        default: {{ return MaterialResult(vec3<f32>(0.0), 1.0); }}\n    }}\n}}\n"
    );
    include_str!("../shaders/scene.wgsl")
        .replace("// MATERIAL_FUNCTIONS", &functions)
        .replace("// MATERIAL_DISPATCH", &dispatch)
}

fn create_scene_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    source: &str,
) -> Result<wgpu::RenderPipeline, String> {
    let module = naga::front::wgsl::parse_str(source).map_err(|error| {
        format!(
            "Generated scene WGSL is invalid: {}",
            error.emit_to_string(source)
        )
    })?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map_err(|error| format!("Generated scene WGSL failed validation: {error}"))?;

    device.push_error_scope(wgpu::ErrorFilter::Validation);
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Wisp scene shader"),
        source: wgpu::ShaderSource::Wgsl(Cow::Owned(source.to_string())),
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Wisp 3D scene pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: "vertex_main",
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<[f32; 10]>() as wgpu::BufferAddress,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &VERTEX_ATTRIBUTES,
            }],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: "fragment_main",
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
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
    if let Some(error) = pollster::block_on(device.pop_error_scope()) {
        return Err(format!("WGPU rejected the material pipeline: {error}"));
    }
    Ok(pipeline)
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
