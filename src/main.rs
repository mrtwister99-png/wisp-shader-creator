use egui_wgpu::{Renderer, ScreenDescriptor};
use glam::Vec3;
use std::sync::Arc;
use std::time::Instant;
use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::PhysicalKey,
    window::{Window, WindowId},
};
use wisp_shader_creator::program::{
    remove_source_command, reorder_source_command, CameraSettings, Project,
};
use wisp_shader_creator::timeline::{compile, evaluate, Timeline};
use wisp_shader_creator::viewport::fit_points;

const APP_BACKGROUND: egui::Color32 = egui::Color32::from_rgb(222, 222, 222);
const BURGUNDY: egui::Color32 = egui::Color32::from_rgb(92, 0, 0);
const SKY_BLUE: egui::Color32 = egui::Color32::from_rgb(88, 187, 245);

struct Graphics {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
}

struct App {
    window: Option<Arc<Window>>,
    graphics: Option<Graphics>,
    context: egui::Context,
    raw_input: egui::RawInput,
    project: Project,
    timeline: Timeline,
    draft_source: String,
    source_draft_error: Option<String>,
    project_io_error: Option<String>,
    scene_time: f32,
    playing: bool,
    follow_end: bool,
    selected_tile: Option<usize>,
    last_frame: Instant,
    fps: f32,
    camera_yaw: f32,
    camera_pitch: f32,
    camera_distance: f32,
    camera_target: Vec3,
    camera_pan: egui::Vec2,
    modifiers: egui::Modifiers,
}

impl App {
    fn new() -> Self {
        let project = Project::late_spark();
        let timeline = compile(&project.source).expect("default project must compile");
        let draft_source = project.source.clone();
        Self {
            window: None,
            graphics: None,
            context: egui::Context::default(),
            raw_input: egui::RawInput::default(),
            project,
            timeline,
            draft_source,
            source_draft_error: None,
            project_io_error: None,
            scene_time: 0.0,
            playing: false,
            follow_end: false,
            selected_tile: None,
            last_frame: Instant::now(),
            fps: 60.0,
            camera_yaw: -0.75,
            camera_pitch: 0.55,
            camera_distance: 16.0,
            camera_target: Vec3::ZERO,
            camera_pan: egui::Vec2::ZERO,
            modifiers: egui::Modifiers::default(),
        }
    }

    fn set_project(&mut self, project: Project) {
        if let Err(error) = project.camera.validate() {
            self.project_io_error = Some(error);
            return;
        }
        match compile(&project.source) {
            Ok(timeline) => {
                self.timeline = timeline;
                self.project = project;
                self.draft_source = self.project.source.clone();
                self.source_draft_error = None;
                self.project_io_error = None;
                self.scene_time = 0.0;
                self.frame_drawing();
            }
            Err(error) => self.source_draft_error = Some(error),
        }
    }

    fn camera_settings(&self) -> CameraSettings {
        CameraSettings {
            yaw: self.camera_yaw,
            pitch: self.camera_pitch,
            distance: self.camera_distance,
            target: [
                self.camera_target.x,
                self.camera_target.y,
                self.camera_target.z,
            ],
            pan: [self.camera_pan.x, self.camera_pan.y],
        }
    }

    fn restore_camera(&mut self, camera: &CameraSettings) {
        self.camera_yaw = camera.yaw;
        self.camera_pitch = camera.pitch.clamp(-1.45, 1.45);
        self.camera_distance = camera.distance.clamp(0.5, 1000.0);
        self.camera_target = Vec3::new(camera.target[0], camera.target[1], camera.target[2]);
        self.camera_pan = egui::vec2(camera.pan[0], camera.pan[1]);
    }

    fn reorder_tile(&mut self, from_line: usize, to_line: usize) {
        if self.source_draft_error.is_some() {
            return;
        }
        let candidate = match reorder_source_command(&self.project.source, from_line, to_line) {
            Ok(candidate) => candidate,
            Err(error) => {
                self.source_draft_error = Some(error);
                return;
            }
        };
        match compile(&candidate) {
            Ok(timeline) => {
                let time = self.scene_time.min(timeline.scene_end());
                self.project.source = candidate.clone();
                self.draft_source = candidate;
                self.timeline = timeline;
                self.scene_time = if self.follow_end && !self.playing {
                    self.timeline.scene_end()
                } else {
                    time
                };
                self.selected_tile = Some(to_line);
            }
            Err(error) => {
                self.draft_source = candidate;
                self.source_draft_error = Some(error);
            }
        }
    }

    fn delete_tile(&mut self, line_index: usize) {
        if self.source_draft_error.is_some() {
            return;
        }
        let candidate = match remove_source_command(&self.project.source, line_index) {
            Ok(candidate) => candidate,
            Err(error) => {
                self.source_draft_error = Some(error);
                return;
            }
        };
        match compile(&candidate) {
            Ok(timeline) => {
                let keep_time = self.scene_time.min(timeline.scene_end());
                self.project.source = candidate.clone();
                self.draft_source = candidate;
                self.timeline = timeline;
                self.scene_time = if self.follow_end && !self.playing {
                    self.timeline.scene_end()
                } else {
                    keep_time
                };
                let source_lines: Vec<&str> = self.project.source.lines().collect();
                self.selected_tile = source_lines
                    .iter()
                    .enumerate()
                    .skip(line_index)
                    .find(|(_, line)| {
                        let line = line.trim();
                        !line.is_empty() && !line.starts_with('#') && !line.starts_with("//")
                    })
                    .map(|(index, _)| index)
                    .or_else(|| {
                        source_lines
                            .iter()
                            .enumerate()
                            .take(line_index)
                            .rev()
                            .find(|(_, line)| {
                                let line = line.trim();
                                !line.is_empty()
                                    && !line.starts_with('#')
                                    && !line.starts_with("//")
                            })
                            .map(|(index, _)| index)
                    });
            }
            Err(error) => {
                self.draft_source = candidate;
                self.source_draft_error = Some(error);
            }
        }
    }

    fn handle_tile_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() || self.source_draft_error.is_some() {
            return;
        }
        let shortcuts = ctx.input(|input| {
            (
                input.modifiers.alt && input.key_pressed(egui::Key::ArrowUp),
                input.modifiers.alt && input.key_pressed(egui::Key::ArrowDown),
                input.key_pressed(egui::Key::Delete),
            )
        });
        let Some(selected) = self.selected_tile else {
            return;
        };
        if shortcuts.0 || shortcuts.1 {
            self.move_selected_tile(shortcuts.0);
        } else if shortcuts.2 {
            self.delete_tile(selected);
        }
    }

    fn move_selected_tile(&mut self, upwards: bool) {
        let Some(selected) = self.selected_tile else {
            return;
        };
        let indices: Vec<usize> = self
            .project
            .source
            .lines()
            .enumerate()
            .filter_map(|(index, line)| {
                let line = line.trim();
                (!line.is_empty() && !line.starts_with('#') && !line.starts_with("//"))
                    .then_some(index)
            })
            .collect();
        if let Some(position) = indices.iter().position(|index| *index == selected) {
            let target = if upwards {
                position.checked_sub(1).map(|previous| indices[previous])
            } else {
                indices.get(position + 1).copied()
            };
            if let Some(target) = target {
                self.reorder_tile(selected, target);
            }
        }
    }

    fn frame_drawing(&mut self) {
        let mut points = Vec::new();
        points.extend(self.timeline.points().iter().map(|point| point.position));
        for stroke in self.timeline.strokes() {
            points.extend(stroke.vertices.iter().map(|vertex| vertex.position));
        }
        for movement in self.timeline.movements() {
            points.push(movement.from);
            points.push(movement.to);
        }
        if let Some((center, radius)) = fit_points(&points) {
            self.camera_target = center;
            self.camera_distance = radius * 1.2;
            self.camera_pan = egui::Vec2::ZERO;
        }
    }

    fn try_source_edit(&mut self) {
        match compile(&self.draft_source) {
            Ok(timeline) => {
                let keep_time = self.scene_time.min(timeline.scene_end());
                self.timeline = timeline;
                self.project.source = self.draft_source.clone();
                self.source_draft_error = None;
                self.scene_time = if self.follow_end && !self.playing {
                    self.timeline.scene_end()
                } else {
                    keep_time
                };
            }
            Err(error) => self.source_draft_error = Some(error),
        }
    }

    fn append_command(&mut self, command: &str) {
        if self.source_draft_error.is_some() {
            return;
        }
        if !self.project.source.ends_with('\n') {
            self.project.source.push('\n');
        }
        self.project.source.push_str(command);
        self.project.source.push('\n');
        self.draft_source = self.project.source.clone();
        self.try_source_edit();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        self.frame_drawing();
        let attributes = Window::default_attributes()
            .with_title("Wisp Shader Creator")
            .with_inner_size(winit::dpi::LogicalSize::new(1280, 800));
        let window = Arc::new(event_loop.create_window(attributes).unwrap());
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });
        let surface = instance.create_surface(window.clone()).unwrap();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits::default(),
                required_features: wgpu::Features::empty(),
                label: Some("Wisp device"),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .unwrap();
        let size = window.inner_size();
        let surface_format = surface.get_capabilities(&adapter).formats[0];
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: Vec::new(),
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let renderer = Renderer::new(&device, surface_format, None, 1, false);
        self.graphics = Some(Graphics {
            surface,
            device,
            queue,
            config,
            renderer,
        });
        self.window = Some(window);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let (Some(window), Some(graphics)) = (&self.window, &mut self.graphics) {
                    if size.width > 0 && size.height > 0 {
                        graphics.config.width = size.width;
                        graphics.config.height = size.height;
                        graphics
                            .surface
                            .configure(&graphics.device, &graphics.config);
                    }
                    let scale = window.scale_factor() as f32;
                    self.context.set_pixels_per_point(scale);
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.context.set_pixels_per_point(scale_factor as f32);
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(window) = &self.window {
                    let scale = window.scale_factor() as f32;
                    self.raw_input
                        .events
                        .push(egui::Event::PointerMoved(egui::pos2(
                            position.x as f32 / scale,
                            position.y as f32 / scale,
                        )));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let egui_button = match button {
                    MouseButton::Left => egui::PointerButton::Primary,
                    MouseButton::Right => egui::PointerButton::Secondary,
                    MouseButton::Middle => egui::PointerButton::Middle,
                    _ => egui::PointerButton::Primary,
                };
                self.raw_input.events.push(egui::Event::PointerButton {
                    pos: self
                        .context
                        .pointer_hover_pos()
                        .unwrap_or(egui::pos2(0.0, 0.0)),
                    button: egui_button,
                    pressed: state == ElementState::Pressed,
                    modifiers: self.modifiers,
                });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x * 40.0, y * 40.0),
                    MouseScrollDelta::PixelDelta(delta) => (delta.x as f32, delta.y as f32),
                };
                self.raw_input.events.push(egui::Event::MouseWheel {
                    delta: egui::Vec2::new(x, y),
                    modifiers: self.modifiers,
                    unit: egui::MouseWheelUnit::Line,
                });
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                let state = modifiers.state();
                let ctrl = state.control_key();
                self.modifiers = egui::Modifiers {
                    alt: state.alt_key(),
                    ctrl,
                    shift: state.shift_key(),
                    mac_cmd: false,
                    command: ctrl,
                };
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    use winit::keyboard::KeyCode;
                    let key = match code {
                        KeyCode::Backspace => Some(egui::Key::Backspace),
                        KeyCode::Delete => Some(egui::Key::Delete),
                        KeyCode::Enter => Some(egui::Key::Enter),
                        KeyCode::ArrowLeft => Some(egui::Key::ArrowLeft),
                        KeyCode::ArrowRight => Some(egui::Key::ArrowRight),
                        KeyCode::ArrowUp => Some(egui::Key::ArrowUp),
                        KeyCode::ArrowDown => Some(egui::Key::ArrowDown),
                        KeyCode::Home => Some(egui::Key::Home),
                        KeyCode::End => Some(egui::Key::End),
                        KeyCode::Tab => Some(egui::Key::Tab),
                        _ => None,
                    };
                    if let Some(key) = key {
                        self.raw_input.events.push(egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed: event.state == ElementState::Pressed,
                            repeat: event.repeat,
                            modifiers: self.modifiers,
                        });
                    }
                }
                if event.state == ElementState::Pressed {
                    if let Some(text) = event.text {
                        self.raw_input
                            .events
                            .push(egui::Event::Text(text.to_string()));
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let delta = (now - self.last_frame).as_secs_f32();
                self.last_frame = now;
                self.fps = self.fps * 0.92 + (1.0 / delta.max(0.001)) * 0.08;
                if self.playing {
                    self.scene_time += delta;
                    if self.scene_time >= self.timeline.scene_end() {
                        self.scene_time = self.timeline.scene_end();
                        self.playing = false;
                    }
                }

                let window_size = self.window.as_ref().unwrap().inner_size();
                let scale = self.window.as_ref().unwrap().scale_factor() as f32;
                self.raw_input.screen_rect = Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(
                        window_size.width as f32 / scale,
                        window_size.height as f32 / scale,
                    ),
                ));
                self.context.set_pixels_per_point(scale);

                let ui_context = self.context.clone();
                let full_output = ui_context.run(std::mem::take(&mut self.raw_input), |ctx| {
                    self.ui(ctx);
                });

                let paint_jobs =
                    ui_context.tessellate(full_output.shapes, full_output.pixels_per_point);
                if let Some(graphics) = &mut self.graphics {
                    for (id, image_delta) in &full_output.textures_delta.set {
                        graphics.renderer.update_texture(
                            &graphics.device,
                            &graphics.queue,
                            *id,
                            image_delta,
                        );
                    }
                    for id in &full_output.textures_delta.free {
                        graphics.renderer.free_texture(id);
                    }

                    let frame = match graphics.surface.get_current_texture() {
                        Ok(frame) => frame,
                        Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                            graphics
                                .surface
                                .configure(&graphics.device, &graphics.config);
                            return;
                        }
                        Err(error) => {
                            eprintln!("Surface error: {error}");
                            return;
                        }
                    };
                    let view = frame
                        .texture
                        .create_view(&wgpu::TextureViewDescriptor::default());
                    let mut encoder =
                        graphics
                            .device
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("Wisp encoder"),
                            });
                    {
                        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("Clear"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: &view,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(wgpu::Color {
                                        r: 222.0 / 255.0,
                                        g: 222.0 / 255.0,
                                        b: 222.0 / 255.0,
                                        a: 1.0,
                                    }),
                                    store: wgpu::StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                        });
                    }
                    let mut encoder = encoder;
                    graphics.renderer.update_buffers(
                        &graphics.device,
                        &graphics.queue,
                        &mut encoder,
                        &paint_jobs,
                        &ScreenDescriptor {
                            size_in_pixels: [graphics.config.width, graphics.config.height],
                            pixels_per_point: full_output.pixels_per_point,
                        },
                    );
                    let mut render_pass = encoder
                        .begin_render_pass(&wgpu::RenderPassDescriptor {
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
                        })
                        .forget_lifetime();
                    render_pass.set_scissor_rect(
                        0,
                        0,
                        graphics.config.width,
                        graphics.config.height,
                    );
                    graphics.renderer.render(
                        &mut render_pass,
                        &paint_jobs,
                        &ScreenDescriptor {
                            size_in_pixels: [graphics.config.width, graphics.config.height],
                            pixels_per_point: full_output.pixels_per_point,
                        },
                    );
                    drop(render_pass);
                    graphics.queue.submit(Some(encoder.finish()));
                    frame.present();
                }
                let _ = self.window.as_ref().unwrap().request_redraw();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

impl App {
    fn ui(&mut self, ctx: &egui::Context) {
        self.handle_tile_shortcuts(ctx);
        egui::TopBottomPanel::top("title")
            .exact_height(38.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(egui::RichText::new("WISP").strong().color(BURGUNDY));
                    ui.label(egui::RichText::new("Shader Creator").color(BURGUNDY));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Save").clicked() {
                            let mut project = self.project.clone();
                            project.camera = self.camera_settings();
                            match project
                                .camera
                                .validate()
                                .and_then(|()| {
                                    serde_json::to_string_pretty(&project)
                                        .map_err(|error| error.to_string())
                                })
                                .and_then(|json| {
                                    std::fs::write("wisp-project.json", json)
                                        .map_err(|error| error.to_string())
                                }) {
                                Ok(()) => self.project_io_error = None,
                                Err(error) => {
                                    self.project_io_error =
                                        Some(format!("Could not save project: {error}"));
                                }
                            }
                        }
                        if ui.button("Load").clicked() {
                            match std::fs::read_to_string("wisp-project.json") {
                                Ok(json) => match serde_json::from_str::<Project>(&json) {
                                    Ok(project) => {
                                        let camera = project.camera.clone();
                                        self.set_project(project);
                                        if self.project_io_error.is_none()
                                            && self.source_draft_error.is_none()
                                        {
                                            self.restore_camera(&camera);
                                        }
                                    }
                                    Err(error) => {
                                        self.project_io_error =
                                            Some(format!("Could not read project file: {error}"));
                                    }
                                },
                                Err(error) => {
                                    self.project_io_error =
                                        Some(format!("Could not open project file: {error}"));
                                }
                            }
                        }
                    });
                });
            });

        egui::SidePanel::left("left")
            .resizable(true)
            .default_width(410.0)
            .show(ctx, |ui| {
                ui.set_min_height(ctx.available_rect().height());
                ui.horizontal(|ui| {
                    if ui.button("Late Spark").clicked() {
                        self.set_project(Project::late_spark());
                    }
                    if ui.button("Neon Helix").clicked() {
                        self.set_project(Project::neon_helix());
                    }
                });

                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("COMMAND PALETTE")
                        .small()
                        .color(BURGUNDY),
                );
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new("↓ Down 10 / 2 s")
                                    .min_size(egui::vec2(150.0, 44.0)),
                            )
                            .clicked()
                        {
                            self.append_command("DOWN 10 OVER 2");
                        }
                        if ui
                            .add(
                                egui::Button::new("↑ Up 10 / 2 s")
                                    .min_size(egui::vec2(150.0, 44.0)),
                            )
                            .clicked()
                        {
                            self.append_command("UP 10 OVER 2");
                        }
                        if ui
                            .add(
                                egui::Button::new("→ Forward 1 / 1 s")
                                    .min_size(egui::vec2(150.0, 44.0)),
                            )
                            .clicked()
                        {
                            self.append_command("FORWARD 1 OVER 1");
                        }
                    });
                });
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new("● Point cyan").min_size(egui::vec2(150.0, 44.0)),
                            )
                            .clicked()
                        {
                            self.append_command("POINT origin MATERIAL cyan");
                        }
                        if ui
                            .add(
                                egui::Button::new("◯ Begin stroke")
                                    .min_size(egui::vec2(150.0, 44.0)),
                            )
                            .clicked()
                        {
                            self.append_command("BEGIN_STROKE ribbon MATERIAL cyan");
                        }
                        if ui
                            .add(
                                egui::Button::new("■ End stroke").min_size(egui::vec2(150.0, 44.0)),
                            )
                            .clicked()
                        {
                            self.append_command("END_STROKE");
                        }
                    });
                });
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .add(egui::Button::new("◷ Wait 1 s").min_size(egui::vec2(150.0, 44.0)))
                            .clicked()
                        {
                            self.append_command("WAIT 1");
                        }
                        if ui
                            .add(
                                egui::Button::new("AT 1 point pink")
                                    .min_size(egui::vec2(150.0, 44.0)),
                            )
                            .clicked()
                        {
                            self.append_command("AT 1 SET POINT origin MATERIAL pink");
                        }
                        if ui
                            .add(
                                egui::Button::new("Offset -1.5 point")
                                    .min_size(egui::vec2(150.0, 44.0)),
                            )
                            .clicked()
                        {
                            self.append_command("OFFSET -1.5 SET POINT origin MATERIAL pink");
                        }
                    });
                });
                if ui
                    .add(egui::Button::new("▣ Layer ink").min_size(egui::vec2(150.0, 44.0)))
                    .clicked()
                {
                    self.append_command("LAYER ink");
                }

                ui.separator();
                ui.label(egui::RichText::new("PROGRAM TILES").small().color(BURGUNDY));
                ui.label(egui::RichText::new("Drag tiles · Alt+↑/↓ move · Delete removes").small());
                ui.horizontal(|ui| {
                    if ui.small_button("Move ↑").clicked() {
                        self.move_selected_tile(true);
                    }
                    if ui.small_button("Move ↓").clicked() {
                        self.move_selected_tile(false);
                    }
                    if ui.small_button("Delete").clicked() {
                        if let Some(selected) = self.selected_tile {
                            self.delete_tile(selected);
                        }
                    }
                });
                let lines: Vec<String> = self
                    .project
                    .source
                    .lines()
                    .map(|line| line.to_string())
                    .collect();
                egui::ScrollArea::vertical()
                    .max_height(230.0)
                    .show(ui, |ui| {
                        let mut pending_reorder = None;
                        for (index, line) in lines.iter().enumerate() {
                            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                                continue;
                            }
                            let selected = self.selected_tile == Some(index);
                            let response = ui.dnd_drag_source(
                                egui::Id::new(("program_tile", index)),
                                index,
                                |ui| {
                                    ui.add(
                                        egui::Button::new(
                                            egui::RichText::new(format!(
                                                "{:02}  {}",
                                                index + 1,
                                                line
                                            ))
                                            .color(BURGUNDY),
                                        )
                                        .fill(if selected {
                                            SKY_BLUE
                                        } else {
                                            egui::Color32::from_gray(238)
                                        })
                                        .min_size(egui::vec2(360.0, 34.0)),
                                    )
                                },
                            );
                            let drop_from_line = response
                                .response
                                .dnd_hover_payload::<usize>()
                                .filter(|from_line| **from_line != index)
                                .map(|from_line| *from_line);
                            if let Some(from_line) = drop_from_line {
                                let rect = response.response.rect;
                                let marker_y = if from_line < index {
                                    rect.bottom()
                                } else {
                                    rect.top()
                                };
                                ui.painter().line_segment(
                                    [
                                        egui::pos2(rect.left(), marker_y),
                                        egui::pos2(rect.right(), marker_y),
                                    ],
                                    egui::Stroke::new(3.0_f32, BURGUNDY),
                                );
                            }
                            if response.response.clicked() {
                                self.selected_tile = Some(index);
                            }
                            if let Some(from_line) =
                                response.response.dnd_release_payload::<usize>()
                            {
                                pending_reorder = Some((*from_line, index));
                            }
                        }
                        if let Some((from_line, to_line)) = pending_reorder {
                            self.reorder_tile(from_line, to_line);
                        }
                    });

                ui.separator();
                ui.label(egui::RichText::new("LIVE SOURCE").small().color(BURGUNDY));
                if let Some(error) = &self.source_draft_error {
                    ui.label(
                        egui::RichText::new(error).color(egui::Color32::from_rgb(180, 40, 40)),
                    );
                    if ui.button("Revert to last valid source").clicked() {
                        self.draft_source = self.project.source.clone();
                        self.source_draft_error = None;
                    }
                }
                if let Some(error) = &self.project_io_error {
                    ui.label(egui::RichText::new(error).color(egui::Color32::DARK_RED));
                }
                let text_response = egui::TextEdit::multiline(&mut self.draft_source)
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(9)
                    .desired_width(f32::INFINITY)
                    .code_editor()
                    .show(ui);
                if text_response.response.changed() {
                    self.try_source_edit();
                }
            });

        egui::TopBottomPanel::bottom("timeline")
            .exact_height(150.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new("▶").min_size(egui::vec2(34.0, 34.0)))
                        .clicked()
                    {
                        self.playing = true;
                    }
                    if ui
                        .add(egui::Button::new("Ⅱ").min_size(egui::vec2(34.0, 34.0)))
                        .clicked()
                    {
                        self.playing = false;
                    }
                    if ui
                        .add(egui::Button::new("Step").min_size(egui::vec2(54.0, 34.0)))
                        .clicked()
                    {
                        self.playing = false;
                        let next = self
                            .timeline
                            .boundaries()
                            .iter()
                            .copied()
                            .find(|boundary| *boundary > self.scene_time + 0.000_1)
                            .unwrap_or(self.scene_time);
                        self.scene_time = next;
                        self.follow_end = false;
                    }
                    if ui
                        .add(egui::Button::new("Reset").min_size(egui::vec2(54.0, 34.0)))
                        .clicked()
                    {
                        self.scene_time = 0.0;
                        self.playing = false;
                    }
                    if ui
                        .add(egui::Button::new("Instant").min_size(egui::vec2(58.0, 34.0)))
                        .clicked()
                    {
                        self.scene_time = self.timeline.scene_end();
                        self.playing = false;
                    }
                    if ui.checkbox(&mut self.follow_end, "Follow End").changed() {
                        if self.follow_end {
                            self.scene_time = self.timeline.scene_end();
                        }
                    }
                    ui.label(
                        egui::RichText::new(format!("{:.2} s", self.scene_time))
                            .strong()
                            .color(BURGUNDY),
                    );
                });

                ui.add_space(4.0);
                let mut scene_time = self.scene_time;
                let scene_end = self.timeline.scene_end().max(0.1);
                let slider = egui::Slider::new(&mut scene_time, 0.0..=scene_end)
                    .show_value(false)
                    .text("Playhead");
                if ui.add(slider).changed() {
                    self.scene_time = scene_time;
                    self.follow_end = false;
                }
                ui.horizontal(|ui| {
                    let state = evaluate(&self.timeline, self.scene_time);
                    ui.label(format!(
                        "Wisp XYZ {:.2}, {:.2}, {:.2}",
                        state.wisp.x, state.wisp.y, state.wisp.z
                    ));
                    ui.separator();
                    ui.label(format!(
                        "Points {}  Strokes {}",
                        state.points.len(),
                        state.strokes.len()
                    ));
                    ui.separator();
                    ui.label(format!("FPS {:.0}", self.fps));
                    ui.separator();
                    ui.label(format!(
                        "Active movement: {}",
                        state.active_movement.is_some()
                    ));
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.set_min_size(ui.available_size());
            let (viewport_rect, response) =
                ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
            if response.dragged_by(egui::PointerButton::Primary) {
                let delta = response.drag_delta();
                self.camera_yaw -= delta.x * 0.008;
                self.camera_pitch = (self.camera_pitch + delta.y * 0.008).clamp(-1.45, 1.45);
            }
            if response.dragged_by(egui::PointerButton::Secondary) {
                let delta = response.drag_delta();
                self.camera_pan += delta;
            }
            let scroll = ctx.input(|input| input.smooth_scroll_delta.y);
            if response.hovered() && scroll.abs() > 0.01 {
                self.camera_distance = (self.camera_distance - scroll * 0.02).clamp(0.5, 1000.0);
            }
            let painter = ui.painter_at(viewport_rect);
            painter.rect_filled(viewport_rect, 0.0, APP_BACKGROUND);
            let state = evaluate(&self.timeline, self.scene_time);
            self.draw_viewport(&painter, viewport_rect, &state);
            let frame_rect = egui::Rect::from_min_size(
                viewport_rect.right_top() + egui::vec2(-132.0, 12.0),
                egui::vec2(120.0, 30.0),
            );
            if ui
                .put(frame_rect, egui::Button::new("Frame drawing"))
                .clicked()
            {
                self.frame_drawing();
            }
        });

        egui::SidePanel::right("inspector")
            .resizable(true)
            .default_width(280.0)
            .show(ctx, |ui| {
                egui::CollapsingHeader::new("Material rules")
                    .default_open(true)
                    .show(ui, |ui| {
                        for material in &mut self.project.materials {
                            ui.label(egui::RichText::new(&material.name).strong().color(BURGUNDY));
                            let mut source = material.source.clone();
                            let response = egui::TextEdit::multiline(&mut source)
                                .font(egui::TextStyle::Monospace)
                                .desired_rows(5)
                                .show(ui);
                            if response.response.changed() {
                                match wisp_shader_creator::material::compile_expression(&source) {
                                    Ok(_) => material.source = source,
                                    Err(error) => {
                                        ui.label(
                                            egui::RichText::new(error).color(egui::Color32::RED),
                                        );
                                    }
                                }
                            }
                        }
                    });
                egui::CollapsingHeader::new("Layers")
                    .default_open(true)
                    .show(ui, |ui| {
                        for layer in &mut self.project.layer_visibility {
                            ui.checkbox(&mut layer.visible, &layer.name);
                        }
                        let known = self
                            .timeline
                            .points()
                            .iter()
                            .map(|p| p.layer.clone())
                            .chain(self.timeline.strokes().iter().map(|s| s.layer.clone()))
                            .collect::<std::collections::HashSet<_>>();
                        for name in known {
                            if !self
                                .project
                                .layer_visibility
                                .iter()
                                .any(|layer| layer.name == name)
                            {
                                self.project.layer_visibility.push(
                                    wisp_shader_creator::program::LayerVisibility {
                                        name,
                                        visible: true,
                                    },
                                );
                                break;
                            }
                        }
                    });
            });
    }

    fn draw_viewport(
        &mut self,
        painter: &egui::Painter,
        rect: egui::Rect,
        state: &wisp_shader_creator::timeline::SceneState,
    ) {
        let center = rect.center();
        let scale = rect.width().min(rect.height()) * 0.5 / self.camera_distance;
        let sin_yaw = self.camera_yaw.sin();
        let cos_yaw = self.camera_yaw.cos();
        let sin_pitch = self.camera_pitch.sin();
        let cos_pitch = self.camera_pitch.cos();

        let project = |position: Vec3| {
            let relative = position - self.camera_target;
            let x = relative.x * cos_yaw - relative.y * sin_yaw;
            let y = relative.x * sin_yaw + relative.y * cos_yaw;
            let z = relative.z;
            let screen_x = center.x + self.camera_pan.x + x * scale;
            let screen_y = center.y + self.camera_pan.y + (z * cos_pitch - y * sin_pitch) * scale;
            egui::pos2(screen_x, screen_y)
        };

        for grid in -8..=8 {
            let value = grid as f32;
            painter.line_segment(
                [
                    project(Vec3::new(value, -8.0, 0.0)),
                    project(Vec3::new(value, 8.0, 0.0)),
                ],
                egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(190, 190, 190)),
            );
        }
        for grid in -8..=8 {
            let value = grid as f32;
            painter.line_segment(
                [
                    project(Vec3::new(-8.0, value, 0.0)),
                    project(Vec3::new(8.0, value, 0.0)),
                ],
                egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(190, 190, 190)),
            );
        }

        for stroke in &state.strokes {
            if !self
                .project
                .layer_visibility
                .iter()
                .find(|layer| layer.name == stroke.layer)
                .map(|layer| layer.visible)
                .unwrap_or(true)
            {
                continue;
            }
            let color = material_color(&stroke.material);
            for pair in stroke.vertices.windows(2) {
                let edge = egui::Stroke::new(5.0_f32, egui::Color32::from_black_alpha(80));
                painter.line_segment([project(pair[0].position), project(pair[1].position)], edge);
                painter.line_segment(
                    [project(pair[0].position), project(pair[1].position)],
                    egui::Stroke::new(3.0_f32, color),
                );
            }
        }

        for point in &state.points {
            if point.material.is_empty() {
                continue;
            }
            if !self
                .project
                .layer_visibility
                .iter()
                .find(|layer| layer.name == point.layer)
                .map(|layer| layer.visible)
                .unwrap_or(true)
            {
                continue;
            }
            let position = project(point.position);
            painter.circle_filled(position, 7.5, BURGUNDY);
            painter.circle_filled(position, 5.5, material_color(&point.material));
            painter.circle_stroke(
                position,
                8.5,
                egui::Stroke::new(1.5_f32, egui::Color32::from_gray(245)),
            );
        }

        let wisp_position = project(state.wisp);
        painter.circle_filled(wisp_position, 9.0, BURGUNDY);
        painter.circle_filled(wisp_position, 5.5, SKY_BLUE);

        painter.text(
            rect.left_top() + egui::vec2(12.0, 12.0),
            egui::Align2::LEFT_TOP,
            format!("{:.2} s", self.scene_time),
            egui::FontId::proportional(16.0),
            BURGUNDY,
        );

        painter.text(
            rect.right_top() + egui::vec2(-12.0, 12.0),
            egui::Align2::RIGHT_TOP,
            "Frame drawing",
            egui::FontId::proportional(14.0),
            BURGUNDY,
        );
    }
}

fn material_color(name: &str) -> egui::Color32 {
    match name {
        "pink" => egui::Color32::from_rgb(255, 20, 140),
        "pulse" => egui::Color32::from_rgb(245, 30, 185),
        _ => egui::Color32::from_rgb(20, 175, 230),
    }
}

fn main() {
    let event_loop = EventLoop::new().unwrap();
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App::new();
    event_loop.run_app(&mut app).unwrap();
}
