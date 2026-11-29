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
use wisp_shader_creator::dsl::{self, Command, SourceSpan};
use wisp_shader_creator::editor::{EditorError, EditorModel, TileCategory};
use wisp_shader_creator::material::{MaterialDiagnostic, MaterialRegistry};
use wisp_shader_creator::program::{CameraSettings, Project};
use wisp_shader_creator::renderer::Renderer;
use wisp_shader_creator::timeline::{compile_source, evaluate, Timeline};
use wisp_shader_creator::viewport::{
    Camera, MAX_CAMERA_DISTANCE, MAX_CAMERA_PITCH, MIN_CAMERA_DISTANCE, MIN_CAMERA_PITCH,
};

const BURGUNDY: egui::Color32 = egui::Color32::from_rgb(92, 0, 0);
const SKY_BLUE: egui::Color32 = egui::Color32::from_rgb(88, 187, 245);

struct App {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    context: egui::Context,
    raw_input: egui::RawInput,
    project: Project,
    timeline: Timeline,
    editor_model: EditorModel,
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
    selected_tile: Option<Vec<usize>>,
    pending_source_selection: Option<SourceSpan>,
    last_frame: Instant,
    fps: f32,
    modifiers: egui::Modifiers,
    pointer_position: egui::Pos2,
}

impl App {
    fn new() -> Self {
        let project = Project::late_spark();
        let timeline = compile_source(&project.source).expect("default project must compile");
        let editor_model =
            EditorModel::from_source(&project.source).expect("default project source parses");
        let material_registry =
            MaterialRegistry::from_rules(&project.materials).expect("default materials compile");
        let material_drafts = project
            .materials
            .iter()
            .map(|material| (material.name.clone(), material.source.clone()))
            .collect();
        let draft_source = project.source.clone();
        let context = egui::Context::default();
        let mut visuals = egui::Visuals::light();
        visuals.panel_fill = egui::Color32::from_rgb(222, 222, 222);
        context.set_visuals(visuals);
        Self {
            window: None,
            renderer: None,
            context,
            raw_input: egui::RawInput::default(),
            project,
            timeline,
            editor_model,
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
            pending_source_selection: None,
            last_frame: Instant::now(),
            fps: 60.0,
            modifiers: egui::Modifiers::default(),
            pointer_position: egui::Pos2::ZERO,
        }
    }

    fn queue_pointer_moved(&mut self, position: egui::Pos2) {
        self.pointer_position = position;
        self.raw_input
            .events
            .push(egui::Event::PointerMoved(position));
    }

    fn queue_pointer_button(&mut self, button: egui::PointerButton, pressed: bool) {
        self.raw_input.events.push(egui::Event::PointerButton {
            pos: self.pointer_position,
            button,
            pressed,
            modifiers: self.modifiers,
        });
    }

    fn set_project(&mut self, project: Project) {
        if project.version != 1 {
            self.project_io_error =
                Some(format!("Unsupported project version: {}", project.version));
            return;
        }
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
        let editor_model = match EditorModel::from_source(&project.source) {
            Ok(editor) => editor,
            Err(diagnostics) => {
                self.project_io_error = Some(
                    diagnostics
                        .into_iter()
                        .map(|diagnostic| diagnostic.to_string())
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
                self.editor_model = editor_model;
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
                self.selected_tile = None;
                self.pending_source_selection = None;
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
        self.camera.pitch = camera.pitch.clamp(MIN_CAMERA_PITCH, MAX_CAMERA_PITCH);
        self.camera.distance = camera
            .distance
            .clamp(MIN_CAMERA_DISTANCE, MAX_CAMERA_DISTANCE);
        self.camera.target = Vec3::new(camera.target[0], camera.target[1], camera.target[2]);
        self.camera.pan = glam::Vec2::new(camera.pan[0], camera.pan[1]);
    }

    fn reorder_tile(&mut self, from_path: &[usize], to_path: &[usize]) {
        if self.source_draft_error.is_some() {
            return;
        }
        let mut editor = self.editor_model.clone();
        match editor.move_command(from_path, to_path) {
            Ok(()) => self.commit_editor_model(editor, Some(to_path.to_vec())),
            Err(error) => self.source_draft_error = Some(editor_error_message(error)),
        }
    }

    fn delete_tile(&mut self, path: &[usize]) {
        if self.source_draft_error.is_some() {
            return;
        }
        let mut editor = self.editor_model.clone();
        match editor.delete_command(path) {
            Ok(()) => self.commit_editor_model(editor, None),
            Err(error) => self.source_draft_error = Some(editor_error_message(error)),
        }
    }

    fn edit_tile_command(&mut self, path: &[usize], command: Command) {
        if self.source_draft_error.is_some() {
            return;
        }
        let mut editor = self.editor_model.clone();
        match editor.edit_command(path, command) {
            Ok(()) => self.commit_editor_model(editor, Some(path.to_vec())),
            Err(error) => self.source_draft_error = Some(editor_error_message(error)),
        }
    }

    fn commit_editor_model(&mut self, editor: EditorModel, selection: Option<Vec<usize>>) {
        let candidate = editor.source().to_string();
        let selection_span = selection.as_ref().and_then(|path| {
            editor
                .tiles()
                .into_iter()
                .find(|tile| &tile.path == path)
                .map(|tile| tile.span)
        });
        match compile_source(&candidate) {
            Ok(timeline) => {
                let keep_time = self.scene_time.min(timeline.scene_end());
                self.editor_model = editor;
                self.project.source = candidate.clone();
                self.draft_source = candidate;
                self.timeline = timeline;
                self.scene_time = if self.follow_end && !self.playing {
                    self.timeline.scene_end()
                } else {
                    keep_time
                };
                self.source_draft_error = None;
                self.selected_tile = selection;
                self.pending_source_selection = selection_span;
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
        let Some(selected) = self.selected_tile.clone() else {
            return;
        };
        if shortcuts.0 || shortcuts.1 {
            self.move_selected_tile(shortcuts.0);
        } else if shortcuts.2 {
            self.delete_tile(&selected);
        }
    }

    fn move_selected_tile(&mut self, upwards: bool) {
        let Some(selected) = self.selected_tile.clone() else {
            return;
        };
        let parent = &selected[..selected.len().saturating_sub(1)];
        let sibling_paths: Vec<Vec<usize>> = self
            .editor_model
            .tiles()
            .into_iter()
            .map(|tile| tile.path)
            .filter(|path| path.len() == selected.len() && path.starts_with(parent))
            .collect();
        if let Some(position) = sibling_paths.iter().position(|path| *path == selected) {
            let target = if upwards {
                position
                    .checked_sub(1)
                    .map(|previous| sibling_paths[previous].clone())
            } else {
                sibling_paths.get(position + 1).cloned()
            };
            if let Some(target) = target {
                self.reorder_tile(&selected, &target);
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
        let mut editor_model = self.editor_model.clone();
        if let Err(diagnostics) = editor_model.update_source(&self.draft_source) {
            self.source_draft_error = Some(
                diagnostics
                    .into_iter()
                    .map(|diagnostic| diagnostic.to_string())
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            return;
        }
        match compile_source(&self.draft_source) {
            Ok(timeline) => {
                let keep_time = self.scene_time.min(timeline.scene_end());
                self.editor_model = editor_model;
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
        self.append_commands(command);
    }

    fn append_commands(&mut self, source: &str) {
        if self.source_draft_error.is_some() {
            return;
        }
        let parsed = match dsl::parse(source) {
            Ok(program) if !program.statements.is_empty() => program,
            Ok(_) => {
                self.source_draft_error = Some("Tile insertion requires a command".to_string());
                return;
            }
            Err(diagnostics) => {
                self.source_draft_error = Some(
                    diagnostics
                        .into_iter()
                        .map(|diagnostic| diagnostic.to_string())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                return;
            }
        };
        let commands = parsed
            .statements
            .into_iter()
            .map(|statement| statement.command)
            .collect::<Vec<_>>();
        let inserted_count = commands.len();
        let mut editor = self.editor_model.clone();
        let result = if let Some(selected) = &self.selected_tile {
            editor.insert_after_many(selected, commands)
        } else {
            editor.append_many(commands)
        };
        match result {
            Ok(()) => {
                let selection = self
                    .selected_tile
                    .as_ref()
                    .map(|selected| {
                        let mut path = selected.clone();
                        if let Some(index) = path.last_mut() {
                            *index += inserted_count;
                        }
                        path
                    })
                    .or_else(|| editor.tiles().last().map(|tile| tile.path.clone()));
                self.commit_editor_model(editor, selection);
            }
            Err(error) => self.source_draft_error = Some(editor_error_message(error)),
        }
    }
}

fn editor_error_message(error: EditorError) -> String {
    match error {
        EditorError::InvalidDraft => {
            "Tile actions are disabled until the source draft is fixed or reverted".to_string()
        }
        EditorError::InvalidPath => "Selected tile no longer exists".to_string(),
        EditorError::MoveAcrossBlocks => {
            "Tiles can only be moved within the same repeat block".to_string()
        }
        EditorError::Diagnostics(diagnostics) => diagnostics
            .into_iter()
            .map(|diagnostic| diagnostic.to_string())
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

fn source_span_char_range(source: &str, span: SourceSpan) -> egui::text::CCursorRange {
    let start = source[..span.start].chars().count();
    let end = source[..span.end].chars().count();
    egui::text::CCursorRange::two(
        egui::text::CCursor::new(start),
        egui::text::CCursor::new(end),
    )
}

fn timeline_ruler_x(rect: egui::Rect, time: f32, scene_end: f32) -> f32 {
    let ruler_end = scene_end.max(f32::EPSILON);
    rect.left() + time.clamp(0.0, scene_end) / ruler_end * rect.width()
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
                    self.queue_pointer_moved(egui::pos2(
                        position.x as f32 / scale,
                        position.y as f32 / scale,
                    ));
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let egui_button = match button {
                    MouseButton::Left => egui::PointerButton::Primary,
                    MouseButton::Right => egui::PointerButton::Secondary,
                    MouseButton::Middle => egui::PointerButton::Middle,
                    _ => egui::PointerButton::Primary,
                };
                self.queue_pointer_button(egui_button, state == ElementState::Pressed);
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
                egui::ScrollArea::horizontal()
                    .id_source("movement_palette")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new("◎ GOTO 0, 0, 8")
                                        .min_size(egui::vec2(150.0, 44.0)),
                                )
                                .clicked()
                            {
                                self.append_command("GOTO 0 0 8");
                            }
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
                egui::ScrollArea::horizontal()
                    .id_source("drawing_palette")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new("● Point cyan")
                                        .min_size(egui::vec2(150.0, 44.0)),
                                )
                                .clicked()
                            {
                                self.append_command("POINT origin MATERIAL cyan");
                            }
                            if ui
                                .add(
                                    egui::Button::new("◯ Stroke ribbon ↓10 / 2 s")
                                        .min_size(egui::vec2(170.0, 44.0)),
                                )
                                .clicked()
                            {
                                self.append_commands(
                                    "BEGIN_STROKE ribbon MATERIAL cyan\nDOWN 10 OVER 2\nEND_STROKE",
                                );
                            }
                        });
                    });
                egui::ScrollArea::horizontal()
                    .id_source("timeline_palette")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new("◷ Wait 3 s")
                                        .min_size(egui::vec2(150.0, 44.0)),
                                )
                                .clicked()
                            {
                                self.append_command("WAIT 3");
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
                            if ui
                                .add(
                                    egui::Button::new("AT 1.5 ribbon pulse")
                                        .min_size(egui::vec2(150.0, 44.0)),
                                )
                                .clicked()
                            {
                                self.append_command("AT 1.5 SET STROKE ribbon MATERIAL pulse");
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
                        if let Some(selected) = self.selected_tile.clone() {
                            self.delete_tile(&selected);
                        }
                    }
                });
                let tiles = self.editor_model.tiles();
                egui::ScrollArea::vertical()
                    .max_height(230.0)
                    .show(ui, |ui| {
                        let mut pending_reorder = None;
                        for tile in &tiles {
                            let path = tile.path.clone();
                            let source =
                                &self.editor_model.source()[tile.span.start..tile.span.end];
                            let category = match tile.category {
                                TileCategory::Move => "Move",
                                TileCategory::Draw => "Draw",
                                TileCategory::Time => "Time",
                                TileCategory::Layers => "Layers",
                            };
                            let selected = self.selected_tile.as_ref() == Some(&path);
                            let response = ui.dnd_drag_source(
                                egui::Id::new(("program_tile", path.clone())),
                                path.clone(),
                                |ui| {
                                    ui.add(
                                        egui::Button::new(
                                            egui::RichText::new(format!("{category}  {source}"))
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
                            let drop_from_path = response
                                .response
                                .dnd_hover_payload::<Vec<usize>>()
                                .filter(|from_path| **from_path != path)
                                .map(|from_path| from_path.clone());
                            if let Some(from_path) = &drop_from_path {
                                let rect = response.response.rect;
                                let moves_down = from_path.len() == path.len()
                                    && from_path[..from_path.len() - 1] == path[..path.len() - 1]
                                    && from_path[from_path.len() - 1] < path[path.len() - 1];
                                let marker_y = if moves_down {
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
                                self.selected_tile = Some(path.clone());
                                self.pending_source_selection = Some(tile.span);
                            }
                            if let Some(from_path) =
                                response.response.dnd_release_payload::<Vec<usize>>()
                            {
                                pending_reorder = Some((from_path.clone(), path));
                            }
                        }
                        if let Some((from_path, to_path)) = pending_reorder {
                            self.reorder_tile(&from_path, &to_path);
                        }
                    });

                let selected_command = self
                    .selected_tile
                    .as_ref()
                    .and_then(|path| {
                        self.editor_model
                            .tiles()
                            .into_iter()
                            .find(|tile| &tile.path == path)
                    })
                    .map(|tile| (tile.path, tile.command));
                if let Some((path, command)) = selected_command {
                    let mut edited = command;
                    let changed = match &mut edited {
                        Command::Move {
                            distance, duration, ..
                        } => {
                            let mut changed = false;
                            ui.horizontal(|ui| {
                                ui.label("Movement distance");
                                changed |= ui
                                    .add(egui::DragValue::new(distance).speed(0.1).max_decimals(6))
                                    .changed();
                                ui.label("Duration (s)");
                                changed |= ui
                                    .add(egui::DragValue::new(duration).speed(0.1).max_decimals(6))
                                    .changed();
                            });
                            changed
                        }
                        Command::Goto { x, y, z } => {
                            let mut changed = false;
                            ui.horizontal(|ui| {
                                ui.label("Position X / Y / Z");
                                changed |= ui
                                    .add(egui::DragValue::new(x).speed(0.1).max_decimals(6))
                                    .changed();
                                changed |= ui
                                    .add(egui::DragValue::new(y).speed(0.1).max_decimals(6))
                                    .changed();
                                changed |= ui
                                    .add(egui::DragValue::new(z).speed(0.1).max_decimals(6))
                                    .changed();
                            });
                            changed
                        }
                        _ => false,
                    };
                    if changed {
                        self.edit_tile_command(&path, edited);
                    }
                }

                ui.separator();
                ui.label(egui::RichText::new("LIVE SOURCE").small().color(BURGUNDY));
                if let Some(error) = &self.source_draft_error {
                    ui.label(
                        egui::RichText::new(error).color(egui::Color32::from_rgb(180, 40, 40)),
                    );
                    if ui.button("Revert to last valid source").clicked() {
                        self.draft_source = self.project.source.clone();
                        self.editor_model.revert_draft();
                        self.source_draft_error = None;
                    }
                }
                if let Some(error) = &self.project_io_error {
                    ui.label(egui::RichText::new(error).color(egui::Color32::DARK_RED));
                }
                let text_output = egui::TextEdit::multiline(&mut self.draft_source)
                    .id_source("program_source_editor")
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(9)
                    .desired_width(f32::INFINITY)
                    .code_editor()
                    .show(ui);
                if text_output.response.changed() {
                    self.try_source_edit();
                }
                if let Some(span) = self.pending_source_selection.take() {
                    let mut state = text_output.state;
                    state
                        .cursor
                        .set_char_range(Some(source_span_char_range(&self.draft_source, span)));
                    ctx.memory_mut(|memory| memory.request_focus(text_output.response.id));
                    state.store(ctx, text_output.response.id);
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
                let timeline_end = self.timeline.scene_end();
                let slider_end = if timeline_end > 0.0 {
                    timeline_end
                } else {
                    0.1
                };
                let slider = egui::Slider::new(&mut scene_time, 0.0..=slider_end)
                    .show_value(false)
                    .text("Playhead");
                if ui.add(slider).changed() {
                    self.scene_time = scene_time;
                    self.follow_end = false;
                }
                let movement_spans: Vec<(f32, f32)> = self
                    .timeline
                    .movements()
                    .iter()
                    .map(|movement| (movement.start, movement.end))
                    .collect();
                let event_markers: Vec<(f32, String)> = self
                    .timeline
                    .events()
                    .iter()
                    .map(|event| {
                        let target = match event.kind {
                            wisp_shader_creator::dsl::TargetKind::Point => "Point",
                            wisp_shader_creator::dsl::TargetKind::Stroke => "Stroke",
                            wisp_shader_creator::dsl::TargetKind::Layer => "Layer",
                        };
                        (event.time, format!("{target} {}", event.name))
                    })
                    .collect();
                let (ruler_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 32.0),
                    egui::Sense::hover(),
                );
                let ruler_painter = ui.painter_at(ruler_rect);
                let ruler_y = ruler_rect.center().y + 3.0;
                ruler_painter.line_segment(
                    [
                        egui::pos2(ruler_rect.left(), ruler_y),
                        egui::pos2(ruler_rect.right(), ruler_y),
                    ],
                    egui::Stroke::new(1.0_f32, egui::Color32::DARK_GRAY),
                );
                let timeline_x = |time: f32| timeline_ruler_x(ruler_rect, time, timeline_end);
                for (start, end) in movement_spans {
                    let left = timeline_x(start);
                    let right = timeline_x(end).max(left + 2.0);
                    ruler_painter.rect_filled(
                        egui::Rect::from_min_max(
                            egui::pos2(left, ruler_y - 4.0),
                            egui::pos2(right, ruler_y + 4.0),
                        ),
                        2.0,
                        SKY_BLUE,
                    );
                }
                ruler_painter.text(
                    egui::pos2(ruler_rect.left(), ruler_rect.top()),
                    egui::Align2::LEFT_TOP,
                    "0 s",
                    egui::FontId::proportional(10.0),
                    egui::Color32::DARK_GRAY,
                );
                ruler_painter.text(
                    egui::pos2(ruler_rect.right(), ruler_rect.top()),
                    egui::Align2::RIGHT_TOP,
                    format!("{timeline_end:.2} s"),
                    egui::FontId::proportional(10.0),
                    egui::Color32::DARK_GRAY,
                );
                for (index, (time, label)) in event_markers.iter().enumerate() {
                    let x = timeline_x(*time);
                    let marker_center = egui::pos2(x, ruler_y - 8.0 - (index % 2) as f32 * 7.0);
                    let marker_rect =
                        egui::Rect::from_center_size(marker_center, egui::vec2(14.0, 14.0));
                    let response = ui.interact(
                        marker_rect,
                        egui::Id::new(("timeline_event", index)),
                        egui::Sense::click(),
                    );
                    ruler_painter.circle_filled(
                        marker_center,
                        if response.hovered() { 5.0 } else { 4.0 },
                        BURGUNDY,
                    );
                    if response.clicked() {
                        self.scene_time = *time;
                        self.playing = false;
                        self.follow_end = false;
                    }
                    response.on_hover_text(format!("{time:.3} s · {label}"));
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

#[cfg(test)]
mod tests {
    use super::{source_span_char_range, timeline_ruler_x, App};
    use wisp_shader_creator::dsl::SourceSpan;
    use wisp_shader_creator::program::Project;

    #[test]
    fn invalid_timeline_draft_preserves_the_last_valid_editor_model() {
        let mut app = App::new();
        let last_valid_source = app.project.source.clone();
        app.draft_source = "OFFSET -1 SET LAYER ink MATERIAL pink".to_string();

        app.try_source_edit();

        assert_eq!(app.project.source, last_valid_source);
        assert_eq!(app.editor_model.source(), last_valid_source);
        assert!(app.source_draft_error.is_some());
        assert_eq!(app.draft_source, "OFFSET -1 SET LAYER ink MATERIAL pink");
    }

    #[test]
    fn source_span_selection_uses_character_offsets_after_multibyte_text() {
        let selection = source_span_char_range(
            "# λ\nWAIT 2",
            SourceSpan {
                start: 5,
                end: 11,
                line: 2,
                column: 1,
            },
        );

        assert_eq!(selection.secondary.index, 4);
        assert_eq!(selection.primary.index, 10);
    }

    #[test]
    fn unsupported_project_version_does_not_replace_the_open_project() {
        let mut app = App::new();
        let original = app.project.clone();
        let mut unsupported = Project::late_spark();
        unsupported.version = original.version + 1;

        app.set_project(unsupported);

        assert_eq!(app.project.name, original.name);
        assert_eq!(app.project.source, original.source);
        assert!(app.project_io_error.is_some());
    }

    #[test]
    fn out_of_range_camera_project_does_not_replace_the_open_project() {
        let mut app = App::new();
        let original = app.project.clone();
        let original_camera = app.camera.clone();
        let mut invalid = Project::late_spark();
        invalid.camera.target[0] = 1.0e30;

        app.set_project(invalid);

        assert_eq!(app.project.name, original.name);
        assert_eq!(app.project.source, original.source);
        assert_eq!(app.camera, original_camera);
        assert!(app.project_io_error.is_some());
    }

    #[test]
    fn editor_uses_the_light_gray_design_surface() {
        let app = App::new();
        let visuals = &app.context.style().visuals;

        assert!(!visuals.dark_mode);
        assert_eq!(visuals.panel_fill, egui::Color32::from_rgb(222, 222, 222));
    }

    #[test]
    fn editor_ui_handles_a_window_shorter_than_its_fixed_panels() {
        let mut app = App::new();
        let context = app.context.clone();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1.0, 1.0),
            )),
            ..Default::default()
        };

        let _ = context.run(raw_input, |ctx| app.ui(ctx));
    }

    #[test]
    fn short_timeline_event_maps_to_the_labeled_end_of_the_ruler() {
        let ruler = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(200.0, 20.0));

        assert_eq!(timeline_ruler_x(ruler, 0.05, 0.05), ruler.right());
    }

    #[test]
    fn mouse_button_input_uses_the_most_recent_cursor_position() {
        let mut app = App::new();
        let cursor = egui::pos2(42.0, 18.0);

        app.queue_pointer_moved(cursor);
        app.queue_pointer_button(egui::PointerButton::Primary, true);

        match app.raw_input.events.last() {
            Some(egui::Event::PointerButton { pos, .. }) => assert_eq!(*pos, cursor),
            event => panic!("expected pointer button event, got {event:?}"),
        }
    }
}
