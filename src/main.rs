use glam::Vec3;
use std::time::Instant;
use std::{collections::HashMap, sync::Arc};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::PhysicalKey,
    window::{Window, WindowId},
};
use wisp_shader_creator::material::{MaterialDiagnostic, MaterialRegistry};
use wisp_shader_creator::program::{
    remove_source_command, reorder_source_command, CameraSettings, Project,
};
use wisp_shader_creator::renderer::Renderer;
use wisp_shader_creator::timeline::{compile_source, evaluate, Timeline};
use wisp_shader_creator::viewport::Camera;

const BURGUNDY: egui::Color32 = egui::Color32::from_rgb(92, 0, 0);
const SKY_BLUE: egui::Color32 = egui::Color32::from_rgb(88, 187, 245);

struct App {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    context: egui::Context,
    raw_input: egui::RawInput,
    project: Project,
    timeline: Timeline,
    material_registry: MaterialRegistry,
    material_drafts: HashMap<String, String>,
    material_errors: HashMap<String, Vec<MaterialDiagnostic>>,
    camera: Camera,
    viewport_rect: Option<egui::Rect>,
    draft_source: String,
    source_draft_error: Option<String>,
    project_io_error: Option<String>,
    scene_time: f32,
    playing: bool,
    follow_end: bool,
    selected_tile: Option<usize>,
    last_frame: Instant,
    fps: f32,
    modifiers: egui::Modifiers,
}

impl App {
    fn new() -> Self {
        let project = Project::late_spark();
        let timeline = compile_source(&project.source).expect("default project must compile");
        let material_registry =
            MaterialRegistry::from_rules(&project.materials).expect("default materials compile");
        let material_drafts = project
            .materials
            .iter()
            .map(|material| (material.name.clone(), material.source.clone()))
            .collect();
        let draft_source = project.source.clone();
        Self {
            window: None,
            renderer: None,
            context: egui::Context::default(),
            raw_input: egui::RawInput::default(),
            project,
            timeline,
            material_registry,
            material_drafts,
            material_errors: HashMap::new(),
            camera: Camera::default(),
            viewport_rect: None,
            draft_source,
            source_draft_error: None,
            project_io_error: None,
            scene_time: 0.0,
            playing: false,
            follow_end: false,
            selected_tile: None,
            last_frame: Instant::now(),
            fps: 60.0,
            modifiers: egui::Modifiers::default(),
        }
    }

    fn set_project(&mut self, project: Project) {
        if let Err(error) = project.camera.validate() {
            self.project_io_error = Some(error);
            return;
        }
        let material_registry = match MaterialRegistry::from_rules(&project.materials) {
            Ok(registry) => registry,
            Err(diagnostics) => {
                self.project_io_error = Some(
                    diagnostics
                        .into_iter()
                        .map(|diagnostic| diagnostic.message)
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                return;
            }
        };
        match compile_source(&project.source) {
            Ok(timeline) => {
                self.material_registry = material_registry;
                self.timeline = timeline;
                self.project = project;
                self.draft_source = self.project.source.clone();
                self.material_drafts = self
                    .project
                    .materials
                    .iter()
                    .map(|material| (material.name.clone(), material.source.clone()))
                    .collect();
                self.material_errors.clear();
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
            yaw: self.camera.yaw,
            pitch: self.camera.pitch,
            distance: self.camera.distance,
            target: [
                self.camera.target.x,
                self.camera.target.y,
                self.camera.target.z,
            ],
            pan: [self.camera.pan.x, self.camera.pan.y],
        }
    }

    fn restore_camera(&mut self, camera: &CameraSettings) {
        self.camera.yaw = camera.yaw;
        self.camera.pitch = camera.pitch.clamp(-1.45, 1.45);
        self.camera.distance = camera.distance.clamp(0.5, 1000.0);
        self.camera.target = Vec3::new(camera.target[0], camera.target[1], camera.target[2]);
        self.camera.pan = glam::Vec2::new(camera.pan[0], camera.pan[1]);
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
        match compile_source(&candidate) {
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
        match compile_source(&candidate) {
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
        let aspect_ratio = self
            .viewport_rect
            .filter(|rect| rect.height() > 0.0)
            .map(|rect| rect.width() / rect.height())
            .unwrap_or(1.0);
        self.camera.frame_points(&points, aspect_ratio);
    }

    fn try_source_edit(&mut self) {
        match compile_source(&self.draft_source) {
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
        match Renderer::new(window.clone(), &self.material_registry) {
            Ok(renderer) => self.renderer = Some(renderer),
            Err(error) => {
                eprintln!("Could not initialize Wisp graphics: {error}");
                event_loop.exit();
                return;
            }
        }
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
                if let (Some(window), Some(renderer)) = (&self.window, &mut self.renderer) {
                    if size.width > 0 && size.height > 0 {
                        renderer.resize(size);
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
                if let Some(renderer) = &mut self.renderer {
                    let state = evaluate(&self.timeline, self.scene_time);
                    let hidden_layers: Vec<String> = self
                        .project
                        .layer_visibility
                        .iter()
                        .filter(|layer| !layer.visible)
                        .map(|layer| layer.name.clone())
                        .collect();
                    if let Err(error) = renderer.render(
                        &paint_jobs,
                        &full_output.textures_delta,
                        full_output.pixels_per_point,
                        &state,
                        self.scene_time,
                        &self.camera,
                        self.viewport_rect.unwrap_or_else(|| {
                            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO)
                        }),
                        &hidden_layers,
                        &self.material_registry,
                    ) {
                        match error {
                            wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated => {
                                if let Some(window) = &self.window {
                                    renderer.resize(window.inner_size());
                                }
                            }
                            wgpu::SurfaceError::Timeout => {
                                eprintln!("WGPU surface timed out while rendering");
                            }
                            wgpu::SurfaceError::OutOfMemory => {
                                eprintln!("WGPU ran out of memory while rendering");
                                event_loop.exit();
                            }
                        }
                    }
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

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(egui::Color32::TRANSPARENT))
            .show(ctx, |ui| {
                ui.set_min_size(ui.available_size());
                let (viewport_rect, response) =
                    ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
                self.viewport_rect = Some(viewport_rect);
                if response.dragged_by(egui::PointerButton::Primary) {
                    let delta = ctx.input(|input| input.pointer.delta());
                    self.camera.orbit(glam::Vec2::new(delta.x, delta.y));
                }
                if response.dragged_by(egui::PointerButton::Secondary) {
                    let delta = ctx.input(|input| input.pointer.delta());
                    self.camera.pan_screen(
                        glam::Vec2::new(delta.x, delta.y),
                        glam::Vec2::new(viewport_rect.width(), viewport_rect.height()),
                    );
                }
                let scroll = ctx.input(|input| input.smooth_scroll_delta.y);
                if response.hovered() && scroll.abs() > 0.01 {
                    self.camera.zoom(scroll);
                }
                let painter = ui.painter_at(viewport_rect);
                painter.text(
                    viewport_rect.left_top() + egui::vec2(12.0, 12.0),
                    egui::Align2::LEFT_TOP,
                    format!("{:.2} s", self.scene_time),
                    egui::FontId::proportional(16.0),
                    BURGUNDY,
                );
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
                            let name = material.name.clone();
                            let draft = self
                                .material_drafts
                                .entry(name.clone())
                                .or_insert_with(|| material.source.clone());
                            let response = egui::TextEdit::multiline(draft)
                                .font(egui::TextStyle::Monospace)
                                .desired_rows(5)
                                .show(ui);
                            if response.response.changed() {
                                match self.material_registry.update(&name, draft) {
                                    Ok(()) => {
                                        material.source.clone_from(draft);
                                        self.material_errors.remove(&name);
                                    }
                                    Err(diagnostics) => {
                                        self.material_errors.insert(name.clone(), diagnostics);
                                    }
                                }
                            }
                            if let Some(diagnostics) = self.material_errors.get(&name) {
                                for diagnostic in diagnostics {
                                    ui.label(
                                        egui::RichText::new(&diagnostic.message)
                                            .color(egui::Color32::RED),
                                    );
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
}

fn main() {
    let event_loop = EventLoop::new().unwrap();
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App::new();
    event_loop.run_app(&mut app).unwrap();
}
