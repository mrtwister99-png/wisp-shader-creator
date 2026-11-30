use glam::Vec3;
use std::time::Instant;
use std::{collections::HashMap, sync::Arc};
use winit::{
    application::ApplicationHandler,
    event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::PhysicalKey,
    window::Window,
    window::WindowId,
};
use wisp_shader_creator::authoring::{self, Destination, EventMode, Gesture};
use wisp_shader_creator::dsl::{self, Command, Direction, EventTiming, SourceSpan, TargetKind};
use wisp_shader_creator::editor::{EditorError, EditorModel};
use wisp_shader_creator::material::{MaterialDiagnostic, MaterialRegistry};
use wisp_shader_creator::program::{CameraSettings, Project};
use wisp_shader_creator::renderer::Renderer;
use wisp_shader_creator::text;
use wisp_shader_creator::timeline::{compile_source, evaluate, Pose, Timeline};
use wisp_shader_creator::viewport::{
    Camera, ViewBasis, MAX_CAMERA_DISTANCE, MAX_CAMERA_PITCH, MIN_CAMERA_DISTANCE, MIN_CAMERA_PITCH,
};

const BURGUNDY: egui::Color32 = egui::Color32::from_rgb(92, 0, 0);
const SKY_BLUE: egui::Color32 = egui::Color32::from_rgb(88, 187, 245);

/// Where a new command goes when the user clicks the command palette.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum InsertMode {
    After,
    Inside,
    End,
}

/// Command palette entries, kept as typed commands rather than sample strings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PaletteTile {
    Layer,
    Goto,
    Point,
    Stroke,
    Move,
    Turn,
    Wait,
    Repeat,
    Event,
}

#[derive(Clone, Debug)]
enum TileAction {
    Select(Vec<usize>, SourceSpan),
    Delete(Vec<usize>),
    MoveUp(Vec<usize>),
    MoveDown(Vec<usize>),
    AddChild(Vec<usize>, Command),
}

#[derive(Clone, Debug)]
enum InspectorAction {
    Rename(TargetKind, String),
    Insert(Command),
    Replace(Command),
}

#[derive(Clone, Debug)]
struct AuthorCapture {
    commands: Vec<Command>,
    destination: Destination,
    start_pose: Pose,
}

#[derive(Clone, Debug)]
enum AuthorDialog {
    Teleport {
        x: String,
        y: String,
        z: String,
        error: Option<String>,
    },
    Wait {
        seconds: String,
        error: Option<String>,
    },
    Repeat {
        count: String,
        error: Option<String>,
    },
    Layer {
        name: String,
        error: Option<String>,
    },
    Event {
        mode: EventMode,
        magnitude: String,
        target: TargetKind,
        name: String,
        material: String,
        /// True while no text field owns the keyboard, so 1 and 2 can switch
        /// the timing mode without stealing digits from a field.
        mode_keys: bool,
        error: Option<String>,
    },
}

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
    tile_action_error: Option<String>,
    project_io_error: Option<String>,
    insert_mode: InsertMode,
    pending_new_project: bool,
    dirty: bool,
    number_buffers: HashMap<String, String>,
    name_buffers: HashMap<String, String>,
    scene_time: f32,
    playing: bool,
    follow_end: bool,
    selected_tile: Option<Vec<usize>>,
    pending_source_selection: Option<SourceSpan>,
    last_frame: Instant,
    fps: f32,
    modifiers: egui::Modifiers,
    pointer_position: egui::Pos2,
    authoring_enabled: bool,
    flying: bool,
    author_pose: Pose,
    author_destination: Destination,
    author_material: String,
    author_stroke: Option<Vec<usize>>,
    author_capture: Option<AuthorCapture>,
    author_gesture: Option<Gesture>,
    author_preview_commands: Vec<Command>,
    author_preview: Option<Timeline>,
    author_dialog: Option<AuthorDialog>,
    author_status: Option<String>,
    author_saved_camera: Option<Camera>,
    author_saved_enabled: bool,
    author_keys_down: std::collections::HashSet<egui::Key>,
    held_translation: Option<egui::Key>,
    steering: bool,
    raw_mouse: glam::Vec2,
    viewport_hovered: bool,
    cursor_grabbed: bool,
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
        let author_pose = timeline.end_pose();
        let author_material = project
            .materials
            .first()
            .map(|material| material.name.clone())
            .unwrap_or_else(|| "cyan".to_string());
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
            tile_action_error: None,
            project_io_error: None,
            insert_mode: InsertMode::After,
            pending_new_project: false,
            dirty: false,
            number_buffers: HashMap::new(),
            name_buffers: HashMap::new(),
            scene_time: 0.0,
            playing: false,
            follow_end: false,
            selected_tile: None,
            pending_source_selection: None,
            last_frame: Instant::now(),
            fps: 60.0,
            modifiers: egui::Modifiers::default(),
            pointer_position: egui::Pos2::ZERO,
            authoring_enabled: false,
            flying: false,
            author_pose,
            author_destination: Destination::End,
            author_material,
            author_stroke: None,
            author_capture: None,
            author_gesture: None,
            author_preview_commands: Vec::new(),
            author_preview: None,
            author_dialog: None,
            author_status: None,
            author_saved_camera: None,
            author_saved_enabled: false,
            author_keys_down: std::collections::HashSet::new(),
            held_translation: None,
            steering: false,
            raw_mouse: glam::Vec2::ZERO,
            viewport_hovered: false,
            cursor_grabbed: false,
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
                self.tile_action_error = None;
                self.project_io_error = None;
                self.selected_tile = None;
                self.pending_source_selection = None;
                self.scene_time = 0.0;
                self.playing = false;
                self.follow_end = false;
                self.dirty = false;
                self.pending_new_project = false;
                self.number_buffers.clear();
                self.name_buffers.clear();
                self.flying = false;
                self.authoring_enabled = false;
                self.author_pose = self.timeline.end_pose();
                self.author_destination = Destination::End;
                self.author_material = self
                    .project
                    .materials
                    .first()
                    .map(|material| material.name.clone())
                    .unwrap_or_else(|| "cyan".to_string());
                self.author_stroke = None;
                self.author_capture = None;
                self.author_gesture = None;
                self.author_preview_commands.clear();
                self.author_preview = None;
                self.author_dialog = None;
                self.author_status = None;
                self.author_saved_camera = None;
                self.held_translation = None;
                self.author_keys_down.clear();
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

    fn delete_tile(&mut self, path: &[usize]) {
        if self.editor_model.has_invalid_draft() {
            self.tile_action_error = Some(
                "Zdrojový kód obsahuje neplatný návrh, mazání karet je pozastaveno.".to_string(),
            );
            return;
        }
        let mut editor = self.editor_model.clone();
        match editor.delete_command(path) {
            Ok(()) => self.commit_editor_model(editor, None),
            Err(error) => self.tile_action_error = Some(editor_error_message(error)),
        }
    }

    fn edit_tile_command(&mut self, path: &[usize], command: Command) {
        if self.editor_model.has_invalid_draft() {
            self.tile_action_error = Some(
                "Zdrojový kód obsahuje neplatný návrh, úpravy karet jsou pozastaveny.".to_string(),
            );
            return;
        }
        let mut editor = self.editor_model.clone();
        match editor.edit_command(path, command) {
            Ok(()) => self.commit_editor_model(editor, Some(path.to_vec())),
            Err(error) => self.tile_action_error = Some(editor_error_message(error)),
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
                self.tile_action_error = None;
                self.dirty = true;
                self.selected_tile = selection;
                self.pending_source_selection = selection_span;
                self.number_buffers.clear();
                self.name_buffers.clear();
            }
            Err(error) => {
                // The rejected tile action leaves the valid program untouched.
                self.tile_action_error = Some(format!("Program nejde sestavit:\n{error}"));
            }
        }
    }

    fn handle_tile_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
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
        if self.editor_model.has_invalid_draft() {
            self.tile_action_error = Some(
                "Zdrojový kód obsahuje neplatný návrh, přesun karet je pozastaven.".to_string(),
            );
            return;
        }
        let mut editor = self.editor_model.clone();
        match editor.move_tile_by(&selected, upwards) {
            Ok(()) => self.commit_editor_model(editor, Some(selected)),
            Err(error) => self.tile_action_error = Some(editor_error_message(error)),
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
                self.dirty = true;
                self.scene_time = if self.follow_end && !self.playing {
                    self.timeline.scene_end()
                } else {
                    keep_time
                };
            }
            Err(error) => self.source_draft_error = Some(error),
        }
    }
}

fn editor_error_message(error: EditorError) -> String {
    match error {
        EditorError::InvalidDraft => {
            "Zdrojový kód obsahuje neplatný návrh. Opravte ho nebo vraťte poslední platný kód."
                .to_string()
        }
        EditorError::InvalidPath => "Vybraná karta už v programu není.".to_string(),
        EditorError::MoveAcrossBlocks => {
            "Karty lze přesouvat jen v rámci stejné skupiny.".to_string()
        }
        EditorError::GroupExpected => {
            "Vyberte skupinu (Opakovat nebo Tah) nebo pohyb uvnitř tahu.".to_string()
        }
        EditorError::DuplicateName => "Tento název už existuje. Zvolte jiný.".to_string(),
        EditorError::Diagnostics(diagnostics) => format!(
            "Program nejde sestavit:\n{}",
            diagnostics
                .into_iter()
                .map(|diagnostic| diagnostic.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        ),
    }
}

fn source_span_char_range(source: &str, span: SourceSpan) -> egui::text::CCursorRange {
    let start = char_boundary(source, span.start);
    let end = char_boundary(source, span.end);
    egui::text::CCursorRange::two(
        egui::text::CCursor::new(source[..start].chars().count()),
        egui::text::CCursor::new(source[..end].chars().count()),
    )
}

fn char_boundary(source: &str, index: usize) -> usize {
    let mut index = index.min(source.len());
    while index > 0 && !source.is_char_boundary(index) {
        index -= 1;
    }
    index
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
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.author_keys_down.clear();
                    self.held_translation = None;
                    self.raw_mouse = glam::Vec2::ZERO;
                    self.stop_steering();
                    if self.author_gesture.is_some() {
                        self.cancel_gesture();
                    }
                }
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
                        KeyCode::Space => Some(egui::Key::Space),
                        KeyCode::Escape => Some(egui::Key::Escape),
                        KeyCode::KeyA => Some(egui::Key::A),
                        KeyCode::KeyD => Some(egui::Key::D),
                        KeyCode::KeyW => Some(egui::Key::W),
                        KeyCode::KeyO => Some(egui::Key::O),
                        KeyCode::KeyL => Some(egui::Key::L),
                        KeyCode::KeyT => Some(egui::Key::T),
                        KeyCode::KeyX => Some(egui::Key::X),
                        KeyCode::KeyV => Some(egui::Key::V),
                        KeyCode::KeyR => Some(egui::Key::R),
                        KeyCode::KeyM => Some(egui::Key::M),
                        KeyCode::Digit1 => Some(egui::Key::Num1),
                        KeyCode::Digit2 => Some(egui::Key::Num2),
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
                self.advance_authoring(delta);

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
                let render_view = if self.flying {
                    ViewBasis::first_person(
                        self.author_pose.position,
                        self.author_pose.heading,
                        self.author_pose.right,
                    )
                } else {
                    ViewBasis::from_camera(&self.camera)
                };
                let active_timeline = if self.flying {
                    self.author_preview.as_ref().unwrap_or(&self.timeline)
                } else {
                    &self.timeline
                };
                let scene_time = if self.flying {
                    active_timeline.scene_end()
                } else {
                    self.scene_time
                };
                let state = evaluate(active_timeline, scene_time);
                let viewport = self.viewport_rect.unwrap_or_else(|| {
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::ZERO)
                });
                if let Some(renderer) = &mut self.renderer {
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
                        scene_time,
                        &render_view,
                        viewport,
                        &hidden_layers,
                        &self.material_registry,
                        !self.flying,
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

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: DeviceId,
        event: DeviceEvent,
    ) {
        if let DeviceEvent::MouseMotion { delta } = event {
            if self.steering {
                self.raw_mouse += glam::Vec2::new(delta.0 as f32, delta.1 as f32);
            }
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
        // The inspector, palette and transport are allocated first so the
        // central viewport receives only the remaining space.
        self.top_bar(ctx);
        self.left_panel(ctx);
        self.right_panel(ctx);
        self.timeline_panel(ctx);
        self.viewport_panel(ctx);
        self.handle_authoring_input(ctx);
        self.author_dialog(ctx);
        self.new_project_dialog(ctx);
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("title")
            .exact_height(40.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(egui::RichText::new("WISP").strong().color(BURGUNDY));
                    ui.label(egui::RichText::new("Tvůrce shaderů").color(BURGUNDY));
                    ui.separator();
                    if ui.button("Nový projekt").clicked() {
                        if self.dirty {
                            self.pending_new_project = true;
                        } else {
                            self.set_project(Project::empty());
                        }
                    }
                    if ui.button("Uložit").clicked() {
                        self.save_project();
                    }
                    if ui.button("Načíst").clicked() {
                        self.load_project();
                    }
                    ui.separator();
                    if ui.button("The Late Spark").clicked() {
                        self.set_project(Project::late_spark());
                    }
                    if ui.button("Neon Helix").clicked() {
                        self.set_project(Project::neon_helix());
                    }
                    if self.dirty {
                        ui.label(
                            egui::RichText::new("Neuložené změny")
                                .small()
                                .color(BURGUNDY),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(error) = &self.project_io_error {
                            ui.label(
                                egui::RichText::new(error.as_str()).color(egui::Color32::DARK_RED),
                            );
                        }
                    });
                });
            });
    }

    fn save_project(&mut self) {
        let mut project = self.project.clone();
        project.camera = self.camera_settings();
        let result = project
            .camera
            .validate()
            .and_then(|()| {
                serde_json::to_string_pretty(&project).map_err(|error| error.to_string())
            })
            .and_then(|json| {
                std::fs::write("wisp-project.json", json).map_err(|error| error.to_string())
            });
        match result {
            Ok(()) => {
                self.project_io_error = None;
                self.dirty = false;
            }
            Err(error) => {
                self.project_io_error = Some(format!("Projekt se nepodařilo uložit: {error}"));
            }
        }
    }

    fn load_project(&mut self) {
        match std::fs::read_to_string("wisp-project.json") {
            Ok(json) => match serde_json::from_str::<Project>(&json) {
                Ok(project) => {
                    let camera = project.camera.clone();
                    self.set_project(project);
                    if self.project_io_error.is_none() && self.source_draft_error.is_none() {
                        self.restore_camera(&camera);
                    }
                }
                Err(error) => {
                    self.project_io_error =
                        Some(format!("Soubor projektu se nepodařilo přečíst: {error}"));
                }
            },
            Err(error) => {
                self.project_io_error =
                    Some(format!("Soubor projektu se nepodařilo otevřít: {error}"));
            }
        }
    }

    fn new_project_dialog(&mut self, ctx: &egui::Context) {
        if !self.pending_new_project {
            return;
        }
        egui::Window::new("Nový projekt")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label("Zahodit neuložené změny?");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Zahodit a začít znovu").clicked() {
                        self.pending_new_project = false;
                        self.set_project(Project::empty());
                    }
                    if ui.button("Zrušit").clicked() {
                        self.pending_new_project = false;
                    }
                });
            });
    }

    fn left_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("left")
            .resizable(true)
            .default_width(430.0)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("Paleta příkazů")
                        .small()
                        .color(BURGUNDY),
                );
                ui.label(
                    egui::RichText::new(
                        "Kliknutím vložíte kartu. Hodnoty pak upravíte vpravo v poli Vlastnosti karty.",
                    )
                    .small(),
                );
                egui::ScrollArea::horizontal()
                    .id_source("palette_scroll")
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for (tile, label, hint) in [
                                (PaletteTile::Layer, "Vrstva", "Přidá vrstvu."),
                                (
                                    PaletteTile::Goto,
                                    "Přesun na",
                                    "Přesune kreslicí čas na X, Y, Z.",
                                ),
                                (PaletteTile::Point, "Bod", "Položí bod s materiálem."),
                                (
                                    PaletteTile::Stroke,
                                    "Tah",
                                    "Začne nový tah; pohyb přidáte dovnitř.",
                                ),
                                (
                                    PaletteTile::Move,
                                    "Pohyb",
                                    "Pohyb dopředu, nahoru nebo dolů.",
                                ),
                                (PaletteTile::Turn, "Otočení", "Otočení nebo náklon."),
                                (PaletteTile::Wait, "Čekat", "Přidá čekání v sekundách."),
                                (
                                    PaletteTile::Repeat,
                                    "Opakovat",
                                    "Skupina, která se opakuje.",
                                ),
                                (
                                    PaletteTile::Event,
                                    "Událost",
                                    "Změní materiál v určeném čase.",
                                ),
                            ] {
                                if palette_button(ui, label, hint) {
                                    self.palette_click(tile);
                                }
                            }
                        });
                    });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Vkládat:");
                    ui.selectable_value(&mut self.insert_mode, InsertMode::After, "Vložit za");
                    ui.selectable_value(
                        &mut self.insert_mode,
                        InsertMode::Inside,
                        "Přidat dovnitř",
                    );
                    ui.selectable_value(
                        &mut self.insert_mode,
                        InsertMode::End,
                        "Přidat na konec",
                    );
                });
                if let Some(error) = &self.tile_action_error {
                    ui.label(
                        egui::RichText::new(error).color(egui::Color32::from_rgb(180, 40, 40)),
                    );
                }

                ui.separator();
                ui.label(
                    egui::RichText::new("Program z kostiček")
                        .small()
                        .color(BURGUNDY),
                );
                ui.label(
                    egui::RichText::new(
                        "Alt+↑/↓ přesune vybranou kartu, Delete ji smaže. Tah i Opakovat jsou skupiny.",
                    )
                    .small(),
                );
                let statements = self.editor_model.program().statements.clone();
                let active_span = evaluate(&self.timeline, self.scene_time)
                    .active_movement
                    .map(|movement| movement.span);
                let mut draft = TileDraft::default();
                egui::ScrollArea::vertical()
                    .id_source("tile_scroll")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        let mut prefix = Vec::new();
                        draw_tile_tree(
                            ui,
                            &statements,
                            &mut prefix,
                            &self.selected_tile,
                            active_span,
                            &mut draft,
                        );
                    });
                if let Some(action) = draft.action {
                    self.apply_tile_action(action);
                }

                ui.separator();
                ui.label(
                    egui::RichText::new("Zdrojový kód")
                        .small()
                        .color(BURGUNDY),
                );
                if let Some(error) = &self.source_draft_error {
                    ui.label(
                        egui::RichText::new(error).color(egui::Color32::from_rgb(180, 40, 40)),
                    );
                    if ui.button("Vrátit poslední platný kód").clicked() {
                        self.draft_source = self.project.source.clone();
                        self.editor_model.revert_draft();
                        self.source_draft_error = None;
                    }
                }
                let text_output = egui::TextEdit::multiline(&mut self.draft_source)
                    .id_source("program_source_editor")
                    .font(egui::TextStyle::Monospace)
                    .desired_rows(8)
                    .desired_width(f32::INFINITY)
                    .code_editor()
                    .show(ui);
                if text_output.response.changed() {
                    self.try_source_edit();
                }
                if let Some(span) = self.pending_source_selection.take() {
                    // Never apply a stale byte range from the last valid source
                    // to a shorter or invalid draft.
                    if span.end <= self.draft_source.len() {
                        let mut state = text_output.state;
                        state.cursor.set_char_range(Some(source_span_char_range(
                            &self.draft_source,
                            span,
                        )));
                        if ctx.memory(|memory| memory.focused().is_none()) {
                            ctx.memory_mut(|memory| memory.request_focus(text_output.response.id));
                        }
                        state.store(ctx, text_output.response.id);
                    }
                }
                self.sync_selection_from_cursor(ctx, text_output.response.id);
            });
    }

    fn sync_selection_from_cursor(&mut self, ctx: &egui::Context, id: egui::Id) {
        if self.editor_model.has_invalid_draft() || self.draft_source != self.editor_model.source()
        {
            return;
        }
        let Some(state) = egui::text_edit::TextEditState::load(ctx, id) else {
            return;
        };
        let Some(range) = state.cursor.char_range() else {
            return;
        };
        let offset = byte_index(&self.draft_source, range.primary.index);
        let tiles = self.editor_model.tiles();
        let Some(tile) = tiles
            .into_iter()
            .find(|tile| offset >= tile.span.start && offset <= tile.span.end)
        else {
            return;
        };
        if self.selected_tile.as_ref() != Some(&tile.path) {
            self.selected_tile = Some(tile.path);
            self.name_buffers.clear();
            self.number_buffers.clear();
        }
    }

    fn right_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("inspector")
            .resizable(true)
            .default_width(330.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_source("inspector_scroll")
                    .show(ui, |ui| {
                        self.material_panel(ui);
                        self.layer_panel(ui);
                        ui.separator();
                        self.inspector(ui);
                    });
            });
    }

    fn material_panel(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("Materiály")
            .default_open(false)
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
                        .desired_rows(4)
                        .show(ui);
                    if response.response.changed() {
                        self.dirty = true;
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
                                egui::RichText::new(format!(
                                    "Materiál nejde přeložit: {}",
                                    diagnostic.message
                                ))
                                .color(egui::Color32::RED),
                            );
                        }
                    }
                }
            });
    }

    fn layer_panel(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("Vrstvy")
            .default_open(true)
            .show(ui, |ui| {
                let named = self
                    .timeline
                    .layer_names()
                    .map(str::to_string)
                    .collect::<Vec<_>>();
                for name in named {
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
                    }
                }
                for layer in &mut self.project.layer_visibility {
                    if ui.checkbox(&mut layer.visible, &layer.name).changed() {
                        self.dirty = true;
                    }
                }
                ui.label(
                    egui::RichText::new("Skrytí vrstvy nemění trasu Wispa ani čas scény.").small(),
                );
            });
    }

    fn inspector(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new("Vlastnosti karty")
                .small()
                .color(BURGUNDY),
        );
        let Some(path) = self.selected_tile.clone() else {
            ui.label("Vyberte kartu v programu nebo postavte kurzor na příkaz ve zdrojovém kódu.");
            return;
        };
        let Some(tile) = self
            .editor_model
            .tiles()
            .into_iter()
            .find(|tile| tile.path == path)
        else {
            ui.label("Vybraná karta už v programu není.");
            return;
        };
        let command = tile.command.clone();
        let materials = self
            .project
            .materials
            .iter()
            .map(|material| material.name.clone())
            .collect::<Vec<_>>();
        let points = self.editor_model.target_names(TargetKind::Point);
        let strokes = self.editor_model.target_names(TargetKind::Stroke);
        let layers = self.editor_model.target_names(TargetKind::Layer);

        let mut edited = command.clone();
        let mut changed = false;
        let mut action: Option<InspectorAction> = None;
        let key = format!("{path:?}");

        match &mut edited {
            Command::Layer { name } => {
                ui.label(egui::RichText::new("Vrstva").strong().color(BURGUNDY));
                ui.horizontal(|ui| {
                    ui.label("Název");
                    if let Some(new_name) =
                        self.name_field(ui, format!("{key}:layer"), name.as_str())
                    {
                        action = Some(InspectorAction::Rename(TargetKind::Layer, new_name));
                    }
                });
                if !layers.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label("Existující vrstva");
                        egui::ComboBox::from_id_source("existing_layer")
                            .selected_text("—".to_string())
                            .show_ui(ui, |ui| {
                                for candidate in &layers {
                                    if ui
                                        .selectable_label(
                                            name.as_str() == candidate.as_str(),
                                            candidate,
                                        )
                                        .clicked()
                                        && candidate.as_str() != name.as_str()
                                    {
                                        action = Some(InspectorAction::Replace(Command::Layer {
                                            name: candidate.clone(),
                                        }));
                                    }
                                }
                            });
                    });
                }
                ui.label(
                    "Událost na vrstvu mění materiál všech objektů vrstvy, které vznikly před ní.",
                );
            }
            Command::Goto { x, y, z } => {
                ui.label(egui::RichText::new("Přesun na").strong().color(BURGUNDY));
                ui.horizontal(|ui| {
                    ui.label("X");
                    changed |= self.number_field(ui, format!("{key}:x"), x);
                    ui.label("Y");
                    changed |= self.number_field(ui, format!("{key}:y"), y);
                    ui.label("Z");
                    changed |= self.number_field(ui, format!("{key}:z"), z);
                });
            }
            Command::Point { name, material } => {
                ui.label(egui::RichText::new("Bod").strong().color(BURGUNDY));
                ui.horizontal(|ui| {
                    ui.label("Název");
                    if let Some(new_name) =
                        self.name_field(ui, format!("{key}:point"), name.as_str())
                    {
                        action = Some(InspectorAction::Rename(TargetKind::Point, new_name));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Materiál");
                    changed |= material_combo(ui, "point_material", &materials, material);
                });
            }
            Command::BeginStroke { name, material } => {
                ui.label(egui::RichText::new("Tah").strong().color(BURGUNDY));
                ui.horizontal(|ui| {
                    ui.label("Název");
                    if let Some(new_name) =
                        self.name_field(ui, format!("{key}:stroke"), name.as_str())
                    {
                        action = Some(InspectorAction::Rename(TargetKind::Stroke, new_name));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Materiál");
                    changed |= material_combo(ui, "stroke_material", &materials, material);
                });
                if ui.button("+ Přidat pohyb").clicked() {
                    action = Some(InspectorAction::Insert(Command::Move {
                        direction: Direction::Down,
                        distance: 1.0,
                        duration: 1.0,
                    }));
                }
                if ui.button("Smazat celý tah").clicked() {
                    self.delete_tile(&path);
                    return;
                }
            }
            Command::EndStroke => {
                ui.label("Konec tahu je součástí skupiny Tah a needituje se samostatně.");
            }
            Command::Move {
                direction,
                distance,
                duration,
            } => {
                ui.label(egui::RichText::new("Pohyb").strong().color(BURGUNDY));
                ui.horizontal(|ui| {
                    ui.label("Směr");
                    let mut selected = *direction;
                    egui::ComboBox::from_id_source("move_direction")
                        .selected_text(direction_label(selected))
                        .show_ui(ui, |ui| {
                            for candidate in [Direction::Forward, Direction::Up, Direction::Down] {
                                if ui
                                    .selectable_label(
                                        selected == candidate,
                                        direction_label(candidate),
                                    )
                                    .clicked()
                                {
                                    selected = candidate;
                                }
                            }
                        });
                    if selected != *direction {
                        *direction = selected;
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Vzdálenost");
                    changed |= self.number_field(ui, format!("{key}:distance"), distance);
                    ui.label("Doba (s)");
                    changed |= self.number_field(ui, format!("{key}:duration"), duration);
                });
                if *duration < 0.0 {
                    *duration = 0.0;
                }
            }
            Command::Yaw { degrees } | Command::Pitch { degrees } => {
                let is_yaw = matches!(command, Command::Yaw { .. });
                ui.label(egui::RichText::new("Otočení").strong().color(BURGUNDY));
                ui.horizontal(|ui| {
                    ui.label("Typ");
                    if ui.selectable_label(is_yaw, "Otočení (YAW)").clicked() && !is_yaw {
                        action = Some(InspectorAction::Replace(Command::Yaw { degrees: *degrees }));
                    }
                    if ui.selectable_label(!is_yaw, "Náklon (PITCH)").clicked() && is_yaw {
                        action = Some(InspectorAction::Replace(Command::Pitch {
                            degrees: *degrees,
                        }));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Stupně");
                    changed |= self.number_field(ui, format!("{key}:degrees"), degrees);
                });
            }
            Command::Wait { seconds } => {
                ui.label(egui::RichText::new("Čekat").strong().color(BURGUNDY));
                ui.horizontal(|ui| {
                    ui.label("Doba (s)");
                    changed |= self.number_field(ui, format!("{key}:wait"), seconds);
                });
                if *seconds < 0.0 {
                    *seconds = 0.0;
                }
            }
            Command::Repeat { count, .. } => {
                ui.label(egui::RichText::new("Opakovat").strong().color(BURGUNDY));
                ui.horizontal(|ui| {
                    ui.label("Kolikrát");
                    let mut value = *count as u32;
                    if ui
                        .add(egui::DragValue::new(&mut value).speed(0.2))
                        .changed()
                    {
                        *count = (value as usize).clamp(1, dsl::MAX_REPEAT);
                        changed = true;
                    }
                });
                if ui.button("+ Přidat krok").clicked() {
                    action = Some(InspectorAction::Insert(Command::Wait { seconds: 1.0 }));
                }
                ui.label("Tělo se opakuje zadaným počtem. Děti vkládejte tlačítkem nebo kartou Opakovat.");
            }
            Command::Event {
                timing,
                seconds,
                target,
                name,
                material,
            } => {
                ui.label(egui::RichText::new("Událost").strong().color(BURGUNDY));
                let mode = EventMode::from_command(*timing, *seconds);
                let mut selected_mode = mode;
                ui.horizontal(|ui| {
                    ui.label("Kdy");
                    egui::ComboBox::from_id_source("event_mode")
                        .selected_text(selected_mode.label())
                        .show_ui(ui, |ui| {
                            for candidate in [EventMode::At, EventMode::Before, EventMode::After] {
                                if ui
                                    .selectable_label(selected_mode == candidate, candidate.label())
                                    .clicked()
                                {
                                    selected_mode = candidate;
                                }
                            }
                        });
                });
                let mut magnitude = seconds.abs();
                ui.horizontal(|ui| {
                    ui.label(match selected_mode {
                        EventMode::At => "Čas (s)",
                        EventMode::Before => "O kolik dříve (s)",
                        EventMode::After => "O kolik později (s)",
                    });
                    changed |= self.number_field(ui, format!("{key}:event"), &mut magnitude);
                });
                if magnitude < 0.0 {
                    magnitude = 0.0;
                }
                if selected_mode != mode {
                    changed = true;
                }
                *timing = if selected_mode == EventMode::At {
                    EventTiming::At
                } else {
                    EventTiming::Offset
                };
                *seconds = match selected_mode {
                    EventMode::At => magnitude,
                    EventMode::Before => -magnitude,
                    EventMode::After => magnitude,
                };

                ui.horizontal(|ui| {
                    ui.label("Cíl");
                    let mut selected = *target;
                    egui::ComboBox::from_id_source("event_target_kind")
                        .selected_text(target_label(selected))
                        .show_ui(ui, |ui| {
                            for candidate in
                                [TargetKind::Point, TargetKind::Stroke, TargetKind::Layer]
                            {
                                if ui
                                    .selectable_label(
                                        selected == candidate,
                                        target_label(candidate),
                                    )
                                    .clicked()
                                {
                                    selected = candidate;
                                }
                            }
                        });
                    if selected != *target {
                        let names = match selected {
                            TargetKind::Point => &points,
                            TargetKind::Stroke => &strokes,
                            TargetKind::Layer => &layers,
                        };
                        if let Some(first) = names.first() {
                            *target = selected;
                            *name = first.clone();
                            changed = true;
                        } else {
                            self.tile_action_error = Some(format!(
                                "Žádný {} v projektu není. Nejdřív ho přidejte.",
                                target_label(selected).to_lowercase()
                            ));
                        }
                    }
                });
                let names = match *target {
                    TargetKind::Point => &points,
                    TargetKind::Stroke => &strokes,
                    TargetKind::Layer => &layers,
                };
                if names.is_empty() {
                    ui.label(
                        egui::RichText::new(format!(
                            "Žádný {} zatím neexistuje, událost nemá na co mířit.",
                            target_label(*target).to_lowercase()
                        ))
                        .color(egui::Color32::from_rgb(180, 40, 40)),
                    );
                } else {
                    ui.horizontal(|ui| {
                        ui.label("Název");
                        egui::ComboBox::from_id_source("event_target_name")
                            .selected_text(if name.is_empty() {
                                "—".to_string()
                            } else {
                                name.clone()
                            })
                            .show_ui(ui, |ui| {
                                for candidate in names {
                                    if ui.selectable_label(name == candidate, candidate).clicked() {
                                        *name = candidate.clone();
                                        changed = true;
                                    }
                                }
                            });
                    });
                }
                ui.horizontal(|ui| {
                    ui.label("Materiál");
                    changed |= material_combo(ui, "event_material", &materials, material);
                });
            }
        }

        self.show_resolved_timing(ui, &path);

        if let Some(action) = action {
            match action {
                InspectorAction::Rename(kind, new_name) => {
                    let old = command_name(&command);
                    self.rename_target(kind, &old, &new_name);
                }
                InspectorAction::Insert(child) => {
                    let mut editor = self.editor_model.clone();
                    match editor.insert_into(&path, child) {
                        Ok(selection) => self.commit_editor_model(editor, Some(selection)),
                        Err(error) => self.tile_action_error = Some(editor_error_message(error)),
                    }
                }
                InspectorAction::Replace(command) => {
                    self.edit_tile_command(&path, command);
                }
            }
            return;
        }
        if changed {
            self.edit_tile_command(&path, edited);
        }
    }

    fn show_resolved_timing(&mut self, ui: &mut egui::Ui, path: &[usize]) {
        let Some(tile) = self
            .editor_model
            .tiles()
            .into_iter()
            .find(|tile| tile.path == path)
        else {
            return;
        };
        let times = self.timeline.event_times_for_span(tile.span);
        if !times.is_empty() {
            if times.len() > 1 {
                let first = times.iter().copied().fold(f32::INFINITY, f32::min);
                let last = times.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                ui.label(format!(
                    "Spuštění: {}× · časy {} – {}",
                    times.len(),
                    text::seconds(first),
                    text::seconds(last)
                ));
            } else {
                ui.label(format!("Čas scény {}", text::seconds(times[0])));
            }
            if let Command::Event {
                timing: EventTiming::Offset,
                seconds,
                ..
            } = tile.command
            {
                if let Some(entry) = self.timeline.timings_for_span(tile.span).first().copied() {
                    ui.label(format!(
                        "{} − {} = čas scény {}",
                        text::seconds(entry.cursor_before),
                        text::seconds(seconds.abs()),
                        text::seconds(times[0])
                    ));
                }
            }
        } else if let Command::Move { .. } = tile.command {
            if let Some(entry) = self.timeline.timings_for_span(tile.span).first().copied() {
                ui.label(format!(
                    "Čas scény {} – {}",
                    text::seconds(entry.cursor_before),
                    text::seconds(entry.cursor_after)
                ));
            }
        }
    }

    fn name_field(&mut self, ui: &mut egui::Ui, key: String, current: &str) -> Option<String> {
        let buffer = self
            .name_buffers
            .entry(key)
            .or_insert_with(|| current.to_string());
        let response = ui.add(egui::TextEdit::singleline(buffer).desired_width(150.0));
        let done = response.lost_focus()
            || (response.changed() && ui.input(|input| input.key_pressed(egui::Key::Enter)));
        if done {
            let value = buffer.trim().to_string();
            if !value.is_empty() && value != current {
                return Some(value);
            }
        }
        None
    }

    fn number_field(&mut self, ui: &mut egui::Ui, key: String, value: &mut f32) -> bool {
        let buffer = self
            .number_buffers
            .entry(key)
            .or_insert_with(|| text::editable(*value));
        let response = ui.add(egui::TextEdit::singleline(buffer).desired_width(74.0));
        if response.changed() {
            if let Some(parsed) = text::parse_number(buffer) {
                if parsed != *value {
                    *value = parsed;
                    return true;
                }
            }
        }
        if response.lost_focus() {
            *buffer = text::editable(*value);
        }
        false
    }

    fn palette_click(&mut self, tile: PaletteTile) {
        match self.palette_commands(tile) {
            Ok(commands) => self.insert_commands(commands),
            Err(message) => self.tile_action_error = Some(message),
        }
    }

    fn palette_commands(&self, tile: PaletteTile) -> Result<Vec<Command>, String> {
        let material = self
            .project
            .materials
            .first()
            .map(|material| material.name.clone())
            .unwrap_or_else(|| "cyan".to_string());
        let commands = match tile {
            PaletteTile::Layer => vec![Command::Layer {
                name: self.editor_model.unique_name(TargetKind::Layer, "vrstva"),
            }],
            PaletteTile::Goto => vec![Command::Goto {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }],
            PaletteTile::Point => vec![Command::Point {
                name: self.editor_model.unique_name(TargetKind::Point, "origin"),
                material,
            }],
            PaletteTile::Stroke => vec![
                Command::BeginStroke {
                    name: self.editor_model.unique_name(TargetKind::Stroke, "ribbon"),
                    material,
                },
                Command::EndStroke,
            ],
            PaletteTile::Move => vec![Command::Move {
                direction: Direction::Down,
                distance: 1.0,
                duration: 1.0,
            }],
            PaletteTile::Turn => vec![Command::Yaw { degrees: 90.0 }],
            PaletteTile::Wait => vec![Command::Wait { seconds: 1.0 }],
            PaletteTile::Repeat => vec![Command::Repeat {
                count: 2,
                body: Vec::new(),
            }],
            PaletteTile::Event => {
                let (target, name) = if let Some(name) =
                    self.editor_model.target_names(TargetKind::Point).first()
                {
                    (TargetKind::Point, name.clone())
                } else if let Some(name) =
                    self.editor_model.target_names(TargetKind::Stroke).first()
                {
                    (TargetKind::Stroke, name.clone())
                } else if let Some(name) = self.editor_model.target_names(TargetKind::Layer).first()
                {
                    (TargetKind::Layer, name.clone())
                } else {
                    return Err(
                        "Nejdřív přidejte bod, tah nebo vrstvu, na kterou má událost mířit."
                            .to_string(),
                    );
                };
                vec![Command::Event {
                    timing: EventTiming::At,
                    seconds: 1.0,
                    target,
                    name,
                    material,
                }]
            }
        };
        Ok(commands)
    }

    fn insert_commands(&mut self, commands: Vec<Command>) {
        if commands.is_empty() {
            return;
        }
        self.tile_action_error = None;
        if self.editor_model.has_invalid_draft() {
            self.tile_action_error = Some(
                "Zdrojový kód obsahuje neplatný návrh. Opravte ho nebo vraťte poslední platný kód."
                    .to_string(),
            );
            return;
        }
        let mut editor = self.editor_model.clone();
        let result = match self.insert_mode {
            InsertMode::End => editor.append_many(commands),
            InsertMode::After => match self.selected_tile.clone() {
                Some(path) => editor.insert_after_many(&path, commands),
                None => editor.append_many(commands),
            },
            InsertMode::Inside => match self.selected_tile.clone() {
                Some(path) => editor.insert_into_many(&path, commands),
                None => Err(EditorError::GroupExpected),
            },
        };
        match result {
            Ok(selection) => {
                let selection = (!selection.is_empty()).then_some(selection);
                self.commit_editor_model(editor, selection);
            }
            Err(error) => self.tile_action_error = Some(editor_error_message(error)),
        }
    }

    fn apply_tile_action(&mut self, action: TileAction) {
        match action {
            TileAction::Select(path, span) => {
                self.selected_tile = Some(path);
                self.pending_source_selection = Some(span);
                self.name_buffers.clear();
                self.number_buffers.clear();
                self.tile_action_error = None;
            }
            TileAction::Delete(path) => self.delete_tile(&path),
            TileAction::MoveUp(path) => {
                self.selected_tile = Some(path);
                self.move_selected_tile(true);
            }
            TileAction::MoveDown(path) => {
                self.selected_tile = Some(path);
                self.move_selected_tile(false);
            }
            TileAction::AddChild(path, child) => {
                self.selected_tile = Some(path.clone());
                let mut editor = self.editor_model.clone();
                match editor.insert_into(&path, child) {
                    Ok(selection) => self.commit_editor_model(editor, Some(selection)),
                    Err(error) => self.tile_action_error = Some(editor_error_message(error)),
                }
            }
        }
    }

    fn rename_target(&mut self, kind: TargetKind, old: &str, new: &str) {
        if self.editor_model.has_invalid_draft() {
            self.tile_action_error = Some(
                "Nejdřív opravte neplatný zdrojový kód, přejmenování by ho přepsalo.".to_string(),
            );
            return;
        }
        let mut editor = self.editor_model.clone();
        match editor.rename_target(kind, old, new) {
            Ok(()) => {
                let selection = self.selected_tile.clone();
                self.commit_editor_model(editor, selection);
            }
            Err(error) => self.tile_action_error = Some(editor_error_message(error)),
        }
    }

    fn timeline_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("timeline")
            .exact_height(158.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new("▶ Přehrát").min_size(egui::vec2(80.0, 32.0)))
                        .clicked()
                    {
                        self.playing = true;
                    }
                    if ui
                        .add(egui::Button::new("⏸ Pozastavit").min_size(egui::vec2(92.0, 32.0)))
                        .clicked()
                    {
                        self.playing = false;
                    }
                    if ui
                        .add(egui::Button::new("Další krok").min_size(egui::vec2(82.0, 32.0)))
                        .clicked()
                    {
                        self.playing = false;
                        if let Some(next) =
                            next_boundary(self.timeline.boundaries(), self.scene_time)
                        {
                            self.scene_time = next;
                        }
                        self.follow_end = false;
                    }
                    if ui
                        .add(egui::Button::new("Na začátek").min_size(egui::vec2(82.0, 32.0)))
                        .clicked()
                    {
                        self.scene_time = 0.0;
                        self.playing = false;
                        self.follow_end = false;
                    }
                    if ui
                        .add(egui::Button::new("Ukázat výsledek").min_size(egui::vec2(112.0, 32.0)))
                        .clicked()
                    {
                        self.scene_time = self.timeline.scene_end();
                        self.playing = false;
                    }
                    if ui
                        .checkbox(&mut self.follow_end, "Sledovat konec")
                        .changed()
                        && self.follow_end
                    {
                        self.scene_time = self.timeline.scene_end();
                    }
                    ui.label(
                        egui::RichText::new(format!(
                            "Čas scény {}",
                            text::seconds(self.scene_time)
                        ))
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
                    .text("Kreslicí čas");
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
                        (
                            event.time,
                            format!("{} {}", target_label(event.kind), event.name),
                        )
                    })
                    .collect();
                let (ruler_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 34.0),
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
                    format!("{} s", text::decimal(timeline_end)),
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
                    response.on_hover_text(format!("{} · {}", text::seconds(*time), label));
                }
                let playhead_x = timeline_x(self.scene_time);
                ruler_painter.line_segment(
                    [
                        egui::pos2(playhead_x, ruler_rect.top()),
                        egui::pos2(playhead_x, ruler_rect.bottom()),
                    ],
                    egui::Stroke::new(2.0_f32, BURGUNDY),
                );

                ui.horizontal(|ui| {
                    let state = evaluate(&self.timeline, self.scene_time);
                    let hidden: Vec<String> = self
                        .project
                        .layer_visibility
                        .iter()
                        .filter(|layer| !layer.visible)
                        .map(|layer| layer.name.clone())
                        .collect();
                    let visible_points = state
                        .points
                        .iter()
                        .filter(|point| !hidden.iter().any(|layer| layer == &point.layer))
                        .count();
                    let visible_strokes = state
                        .strokes
                        .iter()
                        .filter(|stroke| !hidden.iter().any(|layer| layer == &stroke.layer))
                        .count();
                    ui.label(format!(
                        "Wisp XYZ {} · {} · {}",
                        text::decimal(state.wisp.x),
                        text::decimal(state.wisp.y),
                        text::decimal(state.wisp.z)
                    ));
                    ui.separator();
                    ui.label(format!(
                        "Viditelné body {} · tahy {}",
                        visible_points, visible_strokes
                    ));
                    ui.separator();
                    ui.label(format!("FPS {:.0}", self.fps));
                    ui.separator();
                    ui.label(if state.active_movement.is_some() {
                        "Aktivní pohyb: ano"
                    } else {
                        "Aktivní pohyb: ne"
                    });
                });
            });
    }

    fn viewport_panel(&mut self, ctx: &egui::Context) {
        // CentralPanel is created last so it only gets the remaining space.
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(egui::Color32::TRANSPARENT))
            .show(ctx, |ui| {
                ui.set_min_size(ui.available_size());
                let (viewport_rect, response) =
                    ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
                self.viewport_rect = Some(viewport_rect);
                self.viewport_hovered = response.hovered();
                if self.flying {
                    // Right mouse steers the Wisp itself; the orbit camera is
                    // untouched while flying.
                    let pressed = ctx.input(|input| {
                        input.pointer.button_pressed(egui::PointerButton::Secondary)
                    });
                    if pressed && response.hovered() {
                        self.start_steering();
                    }
                    if self.steering
                        && !ctx.input(|input| {
                            input.pointer.button_down(egui::PointerButton::Secondary)
                        })
                    {
                        self.stop_steering();
                    }
                } else {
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
                }
                let painter = ui.painter_at(viewport_rect);
                painter.text(
                    viewport_rect.left_top() + egui::vec2(12.0, 10.0),
                    egui::Align2::LEFT_TOP,
                    format!("Čas scény {}", text::seconds(self.scene_time)),
                    egui::FontId::proportional(16.0),
                    BURGUNDY,
                );
                if self.flying {
                    let center = viewport_rect.center();
                    let stroke = egui::Stroke::new(1.5_f32, BURGUNDY);
                    for (from, to) in [
                        (egui::vec2(-11.0, 0.0), egui::vec2(-4.0, 0.0)),
                        (egui::vec2(4.0, 0.0), egui::vec2(11.0, 0.0)),
                        (egui::vec2(0.0, -11.0), egui::vec2(0.0, -4.0)),
                        (egui::vec2(0.0, 4.0), egui::vec2(0.0, 11.0)),
                    ] {
                        painter.line_segment([center + from, center + to], stroke);
                    }
                }
                let frame_rect = egui::Rect::from_min_size(
                    viewport_rect.right_top() + egui::vec2(-150.0, 12.0),
                    egui::vec2(138.0, 30.0),
                );
                if ui
                    .put(frame_rect, egui::Button::new("Zobrazit celou kresbu"))
                    .clicked()
                    && !self.flying
                {
                    self.frame_drawing();
                }
                self.authoring_overlay(ctx, viewport_rect);
            });
    }

    fn authoring_overlay(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        egui::Area::new(egui::Id::new("authoring_overlay"))
            .fixed_pos(viewport.left_top() + egui::vec2(8.0, 34.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(egui::Color32::from_white_alpha(228))
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.set_max_width(340.0);
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(self.authoring_enabled, "Psaní příkazy")
                                .clicked()
                            {
                                self.authoring_toggle();
                            }
                            if self.flying {
                                if ui.button("Zpět do editoru").clicked() {
                                    self.exit_flight();
                                }
                            } else if ui.button("Jsem Wispa").clicked() {
                                self.enter_flight();
                            }
                        });
                        ui.label(
                            egui::RichText::new(format!(
                                "Zápis: {}",
                                self.author_destination.label(&self.editor_model)
                            ))
                            .small()
                            .color(BURGUNDY),
                        );
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Materiál").small());
                            let materials: Vec<String> = self
                                .project
                                .materials
                                .iter()
                                .map(|material| material.name.clone())
                                .collect();
                            egui::ComboBox::from_id_source("author_material")
                                .selected_text(self.author_material.clone())
                                .show_ui(ui, |ui| {
                                    for material in materials {
                                        if ui
                                            .selectable_label(
                                                self.author_material == material,
                                                &material,
                                            )
                                            .clicked()
                                        {
                                            self.author_material = material;
                                        }
                                    }
                                });
                            if self.author_stroke.is_some() {
                                ui.label(
                                    egui::RichText::new("Kreslení tahu: zapnuto")
                                        .small()
                                        .color(BURGUNDY),
                                );
                            }
                        });
                        if self.author_capture.is_some() {
                            ui.label(
                                egui::RichText::new("Záznam vzoru: zapnuto")
                                    .small()
                                    .color(BURGUNDY),
                            );
                            ui.label(
                                egui::RichText::new(
                                    "R ukončí záznam a zeptá se na počet opakování.",
                                )
                                .small(),
                            );
                        }
                        if let Some(status) = &self.author_status {
                            ui.label(egui::RichText::new(status).small().color(BURGUNDY));
                        }
                        ui.label(
                            egui::RichText::new(if self.flying {
                                "W/O/L letí, pravé tlačítko + myš řídí (táhni k sobě = nahoru), Esc se vrátí."
                            } else {
                                "A/D otočí, ↑/↓ nakloní, mezerník tah, Tab bod."
                            })
                            .small(),
                        );
                        ui.label(
                            egui::RichText::new("T přesun, X čekat, V vrstva, R vzor, M materiál v čase.")
                                .small(),
                        );
                    });
            });
    }
}

#[derive(Debug)]
enum DialogOutcome {
    None,
    Close,
    Teleport(glam::Vec3),
    Wait(f32),
    Repeat(usize),
    Layer(String),
    Event {
        mode: EventMode,
        magnitude: f32,
        target: TargetKind,
        name: String,
        material: String,
    },
}

impl App {
    fn authoring_toggle(&mut self) {
        self.authoring_enabled = !self.authoring_enabled;
        if self.authoring_enabled && !self.flying {
            self.author_pose = self.timeline.end_pose();
        }
        self.author_status = Some(if self.authoring_enabled {
            "Psaní příkazy: zapnuto. Pište do pohledu.".to_string()
        } else {
            "Psaní příkazy: vypnuto.".to_string()
        });
    }

    fn enter_flight(&mut self) {
        if self.flying {
            return;
        }
        self.author_saved_camera = Some(self.camera.clone());
        self.author_saved_enabled = self.authoring_enabled;
        self.authoring_enabled = true;
        self.flying = true;
        self.playing = false;
        self.author_dialog = None;
        // The starting pose comes from the compiled program, not from the
        // last movement vector.
        self.author_pose = self.timeline.end_pose();
        self.scene_time = self.timeline.scene_end();
        self.author_status = Some("Jsem Wispa: letíte z konce programu.".to_string());
    }

    fn exit_flight(&mut self) {
        if !self.flying {
            return;
        }
        self.cancel_gesture();
        self.stop_steering();
        self.flying = false;
        self.authoring_enabled = self.author_saved_enabled;
        if let Some(camera) = self.author_saved_camera.take() {
            self.camera = camera;
        }
        self.author_stroke = None;
        self.author_destination = Destination::End;
        self.held_translation = None;
        self.author_status = Some("Zpět v editoru.".to_string());
        self.scene_time = self.scene_time.min(self.timeline.scene_end());
    }

    fn start_steering(&mut self) {
        if !self.flying || self.steering || self.author_dialog.is_some() {
            return;
        }
        self.steering = true;
        if self.author_gesture.is_none() {
            self.author_gesture = Some(Gesture::new(self.author_pose, None));
        }
        self.set_cursor_grab(true);
    }

    fn stop_steering(&mut self) {
        if !self.steering {
            return;
        }
        self.steering = false;
        self.set_cursor_grab(false);
        if self
            .author_gesture
            .as_ref()
            .is_some_and(|gesture| gesture.direction().is_none())
        {
            self.author_end_gesture();
        }
    }

    fn set_cursor_grab(&mut self, grab: bool) {
        if self.cursor_grabbed == grab {
            return;
        }
        if let Some(window) = &self.window {
            if grab {
                let _ = window
                    .set_cursor_grab(winit::window::CursorGrabMode::Confined)
                    .or_else(|_| window.set_cursor_grab(winit::window::CursorGrabMode::Locked));
                let _ = window.set_cursor_visible(false);
            } else {
                let _ = window.set_cursor_grab(winit::window::CursorGrabMode::None);
                let _ = window.set_cursor_visible(true);
            }
        }
        self.cursor_grabbed = grab;
    }

    fn author_insert(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if commands.is_empty() {
            return Ok(());
        }
        if let Some(capture) = &mut self.author_capture {
            capture.commands.extend(commands);
            self.author_status = Some("Zapsáno do vzoru.".to_string());
            self.author_preview = None;
            return Ok(());
        }
        let destination = self.author_destination.clone();
        self.author_insert_at(destination, commands)
    }

    fn author_insert_at(
        &mut self,
        destination: Destination,
        commands: Vec<Command>,
    ) -> Result<(), String> {
        if self.editor_model.has_invalid_draft() {
            return Err(
                "Zdrojový kód obsahuje neplatný návrh. Opravte ho nebo vraťte poslední platný kód."
                    .to_string(),
            );
        }
        let mut editor = self.editor_model.clone();
        match destination.insert(&mut editor, commands) {
            Ok(_) => {
                self.commit_editor_model(editor, None);
                self.author_pose = self.timeline.end_pose();
                if self.flying {
                    self.scene_time = self.timeline.scene_end();
                }
                self.author_status = None;
                Ok(())
            }
            Err(error) => {
                let message = editor_error_message(error);
                self.author_status = Some(message.clone());
                Err(message)
            }
        }
    }

    fn author_toggle_trail(&mut self) {
        if self.author_capture.is_some() {
            self.author_status = Some("Během záznamu vzoru nelze přepínat tah.".to_string());
            return;
        }
        if self.author_stroke.take().is_some() {
            self.author_destination = Destination::End;
            self.author_status = Some("Tah ukončen.".to_string());
            return;
        }
        if self.editor_model.has_invalid_draft() {
            self.author_status =
                Some("Zdrojový kód obsahuje neplatný návrh. Tah nelze začít.".to_string());
            return;
        }
        let name = self.editor_model.unique_name(TargetKind::Stroke, "ribbon");
        let material = self.author_material.clone();
        let mut editor = self.editor_model.clone();
        match editor.append_many(vec![
            Command::BeginStroke { name, material },
            Command::EndStroke,
        ]) {
            Ok(path) => {
                let begin = path;
                self.commit_editor_model(editor, Some(begin.clone()));
                self.author_stroke = Some(begin.clone());
                self.author_destination = Destination::Stroke(begin);
                self.author_pose = self.timeline.end_pose();
                if self.flying {
                    self.scene_time = self.timeline.scene_end();
                }
                self.author_status = Some("Kreslení tahu: zapnuto".to_string());
            }
            Err(error) => self.author_status = Some(editor_error_message(error)),
        }
    }

    fn author_point(&mut self) {
        if self.author_capture.is_some() {
            self.author_status = Some("Během záznamu vzoru nelze položit bod.".to_string());
            return;
        }
        let name = self.editor_model.unique_name(TargetKind::Point, "point");
        let material = self.author_material.clone();
        let _ = self.author_insert(vec![Command::Point { name, material }]);
    }

    fn author_start_gesture(&mut self, direction: Direction) {
        if self.author_gesture.is_some() {
            return;
        }
        self.author_gesture = Some(Gesture::new(self.author_pose, Some(direction)));
    }

    fn advance_authoring(&mut self, dt: f32) {
        let mouse = std::mem::take(&mut self.raw_mouse);
        let Some(gesture) = &mut self.author_gesture else {
            return;
        };
        gesture.advance(dt, mouse);
        let pose = gesture.pose();
        let emitted = gesture.take_emitted();
        self.author_pose = pose;
        if !emitted.is_empty() {
            self.author_preview_commands.extend(emitted);
        }
        self.refresh_author_preview();
    }

    fn refresh_author_preview(&mut self) {
        let pending = self.author_preview_commands.clone();
        let capture = self
            .author_capture
            .as_ref()
            .map(|capture| (capture.destination.clone(), capture.commands.clone()));
        let (destination, commands) = if let Some((destination, mut body)) = capture {
            body.extend(pending);
            if body.is_empty() {
                self.author_preview = None;
                return;
            }
            let Ok(repeat) = authoring::repeat_block(1, body) else {
                self.author_preview = None;
                return;
            };
            (destination, vec![repeat])
        } else {
            (self.author_destination.clone(), pending)
        };
        if commands.is_empty() {
            self.author_preview = None;
            return;
        }
        let mut editor = self.editor_model.clone();
        if destination.insert(&mut editor, commands).is_err() {
            self.author_preview = None;
            return;
        }
        self.author_preview = compile_source(editor.source()).ok();
    }

    fn author_end_gesture(&mut self) {
        let Some(gesture) = self.author_gesture.take() else {
            return;
        };
        let pose = gesture.pose();
        let elapsed = gesture.elapsed();
        let steered = gesture.has_steering();
        let direction = gesture.direction();
        self.author_preview = None;
        // Sampled steering commands were held back for the live preview; the
        // finished gesture must keep them.
        let mut emitted = std::mem::take(&mut self.author_preview_commands);
        let tap = direction.is_some() && elapsed < authoring::TAP_SECONDS && !steered;
        let commands = if tap {
            vec![authoring::move_tap(direction.unwrap())]
        } else {
            emitted.extend(gesture.finish());
            emitted
        };
        let final_pose = if tap {
            pose.moved(direction.unwrap(), 1.0)
        } else {
            pose
        };
        let capture = self.author_capture.is_some();
        if self.author_insert(commands).is_ok() && capture {
            self.author_pose = final_pose;
        }
        if !capture {
            self.author_pose = self.timeline.end_pose();
        }
    }

    fn cancel_gesture(&mut self) {
        self.author_gesture = None;
        self.author_preview = None;
        self.author_preview_commands.clear();
        self.author_pose = self.timeline.end_pose();
        self.author_status = Some("Nedokončený let byl zahozen.".to_string());
    }

    fn author_toggle_recording(&mut self) {
        if self.author_capture.is_some() {
            self.author_dialog = Some(AuthorDialog::Repeat {
                count: "2".to_string(),
                error: None,
            });
            return;
        }
        if self.editor_model.has_invalid_draft() {
            self.author_status =
                Some("Zdrojový kód obsahuje neplatný návrh. Záznam nelze spustit.".to_string());
            return;
        }
        self.author_dialog = None;
        self.author_capture = Some(AuthorCapture {
            commands: Vec::new(),
            destination: self.author_destination.clone(),
            start_pose: self.author_pose,
        });
        self.author_status = Some("Záznam vzoru: zapnuto".to_string());
        self.author_preview = None;
    }

    fn author_finish_recording(&mut self, count: usize) {
        let Some(capture) = self.author_capture.take() else {
            return;
        };
        match authoring::repeat_block(count, capture.commands.clone()) {
            Ok(repeat) => {
                let mut editor = self.editor_model.clone();
                match capture.destination.insert(&mut editor, vec![repeat]) {
                    Ok(_) => {
                        self.commit_editor_model(editor, None);
                        self.author_pose = self.timeline.end_pose();
                        self.scene_time = self.timeline.scene_end();
                        self.author_dialog = None;
                        self.author_preview = None;
                        self.author_status = Some(format!("Vzor se opakuje {count}×."));
                    }
                    Err(error) => {
                        let message = editor_error_message(error);
                        self.author_capture = Some(capture);
                        self.author_dialog = Some(AuthorDialog::Repeat {
                            count: count.to_string(),
                            error: Some(message),
                        });
                    }
                }
            }
            Err(message) => {
                self.author_capture = Some(capture);
                self.author_dialog = Some(AuthorDialog::Repeat {
                    count: count.to_string(),
                    error: Some(message),
                });
            }
        }
    }

    fn author_cancel_recording(&mut self) {
        let Some(capture) = self.author_capture.take() else {
            return;
        };
        self.author_pose = capture.start_pose;
        self.author_preview = None;
        self.author_preview_commands.clear();
        self.author_status = Some("Záznam vzoru zrušen.".to_string());
    }

    fn dialog_error(&mut self, message: String) {
        match &mut self.author_dialog {
            Some(AuthorDialog::Teleport { error, .. })
            | Some(AuthorDialog::Wait { error, .. })
            | Some(AuthorDialog::Repeat { error, .. })
            | Some(AuthorDialog::Layer { error, .. })
            | Some(AuthorDialog::Event { error, .. }) => *error = Some(message),
            None => self.author_status = Some(message),
        }
    }

    fn author_teleport(&mut self, position: glam::Vec3) -> Result<(), String> {
        if self.author_capture.is_some() {
            return Err("Během záznamu vzoru nelze přeskočit na souřadnice.".to_string());
        }
        if self.author_stroke.is_some() {
            return Err(
                "Uvnitř tahu nelze přeskočit na souřadnice. Ukončete tah mezerníkem.".to_string(),
            );
        }
        self.author_insert(vec![Command::Goto {
            x: position.x,
            y: position.y,
            z: position.z,
        }])
    }

    fn open_author_dialog(&mut self, dialog: AuthorDialog) {
        self.author_dialog = Some(dialog);
    }

    fn handle_authoring_input(&mut self, ctx: &egui::Context) {
        if self.author_dialog.is_some() {
            self.handle_author_dialog_keys(ctx);
            return;
        }
        if !(self.authoring_enabled || self.flying) {
            self.author_keys_down.clear();
            self.held_translation = None;
            return;
        }
        if !(self.flying || self.viewport_hovered) {
            self.author_keys_down.clear();
            return;
        }
        if ctx.wants_keyboard_input() {
            self.author_keys_down.clear();
            return;
        }
        if ctx.input(|input| input.modifiers.command || input.modifiers.alt) {
            self.author_keys_down.clear();
            return;
        }

        let keys = [
            egui::Key::A,
            egui::Key::D,
            egui::Key::W,
            egui::Key::O,
            egui::Key::L,
            egui::Key::Space,
            egui::Key::Tab,
            egui::Key::T,
            egui::Key::X,
            egui::Key::V,
            egui::Key::R,
            egui::Key::M,
            egui::Key::Escape,
            egui::Key::ArrowUp,
            egui::Key::ArrowDown,
        ];
        let mut pressed = Vec::new();
        let mut released = Vec::new();
        for key in keys {
            let down = ctx.input(|input| input.key_down(key));
            let was = self.author_keys_down.contains(&key);
            if down && !was {
                self.author_keys_down.insert(key);
                pressed.push(key);
            } else if !down && was {
                self.author_keys_down.remove(&key);
                released.push(key);
            }
        }
        for key in pressed {
            self.author_press(key);
        }
        for key in released {
            self.author_release(key);
        }
    }

    fn author_press(&mut self, key: egui::Key) {
        let command = match key {
            egui::Key::A => Some(authoring::yaw_tap(true)),
            egui::Key::D => Some(authoring::yaw_tap(false)),
            egui::Key::ArrowUp => Some(authoring::nose_tap(true)),
            egui::Key::ArrowDown => Some(authoring::nose_tap(false)),
            _ => None,
        };
        if let Some(command) = command {
            let _ = self.author_insert(vec![command]);
            if self.author_capture.is_none() {
                self.author_pose = self.timeline.end_pose();
            }
            return;
        }
        match key {
            egui::Key::Space => self.author_toggle_trail(),
            egui::Key::Tab => self.author_point(),
            egui::Key::T => {
                let position = self.author_pose.position;
                self.open_author_dialog(AuthorDialog::Teleport {
                    x: text::editable(position.x),
                    y: text::editable(position.y),
                    z: text::editable(position.z),
                    error: None,
                });
            }
            egui::Key::X => self.open_author_dialog(AuthorDialog::Wait {
                seconds: "1".to_string(),
                error: None,
            }),
            egui::Key::V => {
                if self.author_capture.is_some() {
                    self.author_status =
                        Some("Během záznamu vzoru nelze měnit vrstvu.".to_string());
                    return;
                }
                let name = self
                    .editor_model
                    .target_names(TargetKind::Layer)
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "vrstva".to_string());
                self.open_author_dialog(AuthorDialog::Layer { name, error: None });
            }
            egui::Key::R => self.author_toggle_recording(),
            egui::Key::M => {
                if self.author_capture.is_some() {
                    self.author_status =
                        Some("Během záznamu vzoru nelze vložit materiálovou událost.".to_string());
                    return;
                }
                let materials: Vec<String> = self
                    .project
                    .materials
                    .iter()
                    .map(|material| material.name.clone())
                    .collect();
                let (target, name) = if let Some(name) =
                    self.editor_model.target_names(TargetKind::Point).first()
                {
                    (TargetKind::Point, name.clone())
                } else if let Some(name) =
                    self.editor_model.target_names(TargetKind::Stroke).first()
                {
                    (TargetKind::Stroke, name.clone())
                } else if let Some(name) = self.editor_model.target_names(TargetKind::Layer).first()
                {
                    (TargetKind::Layer, name.clone())
                } else {
                    self.author_status = Some(
                        "Nejdřív přidejte bod, tah nebo vrstvu pro událost materiálu.".to_string(),
                    );
                    return;
                };
                let material = materials
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "cyan".to_string());
                self.open_author_dialog(AuthorDialog::Event {
                    mode: EventMode::At,
                    magnitude: text::editable(self.author_pose_time()),
                    target,
                    name,
                    material,
                    mode_keys: true,
                    error: None,
                });
            }
            egui::Key::Escape => {
                if self.author_capture.is_some() {
                    self.author_cancel_recording();
                } else if self.flying {
                    self.exit_flight();
                } else {
                    self.authoring_enabled = false;
                }
            }
            egui::Key::W | egui::Key::O | egui::Key::L => {
                let direction = match key {
                    egui::Key::W => Direction::Forward,
                    egui::Key::O => Direction::Up,
                    _ => Direction::Down,
                };
                if self.held_translation.is_none() {
                    self.held_translation = Some(key);
                    if let Some(gesture) = &mut self.author_gesture {
                        if gesture.direction().is_none() {
                            gesture.set_direction(direction);
                        }
                    } else {
                        self.author_start_gesture(direction);
                    }
                }
            }
            _ => {}
        }
    }

    fn author_release(&mut self, key: egui::Key) {
        if self.held_translation == Some(key) {
            self.held_translation = None;
            self.author_end_gesture();
            if self.steering && self.author_gesture.is_none() {
                self.author_gesture = Some(Gesture::new(self.author_pose, None));
            }
        }
    }

    /// Drawing time of the end of the program, used as the default for `AT`.
    fn author_pose_time(&self) -> f32 {
        self.timeline.end_pose_time()
    }

    fn handle_author_dialog_keys(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            let dialog = self.author_dialog.take();
            if matches!(dialog, Some(AuthorDialog::Repeat { .. })) {
                self.author_status = Some("Záznam vzoru pokračuje.".to_string());
            }
            return;
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        if let Some(AuthorDialog::Event {
            mode, mode_keys, ..
        }) = &mut self.author_dialog
        {
            if *mode_keys {
                if ctx.input(|input| input.key_pressed(egui::Key::Num1)) {
                    *mode = EventMode::Before;
                    *mode_keys = false;
                } else if ctx.input(|input| input.key_pressed(egui::Key::Num2)) {
                    *mode = EventMode::After;
                    *mode_keys = false;
                }
            }
        }
    }

    fn author_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.author_dialog.take() else {
            return;
        };
        let materials: Vec<String> = self
            .project
            .materials
            .iter()
            .map(|material| material.name.clone())
            .collect();
        let layers = self.editor_model.target_names(TargetKind::Layer);
        let points = self.editor_model.target_names(TargetKind::Point);
        let strokes = self.editor_model.target_names(TargetKind::Stroke);
        let mut outcome = DialogOutcome::None;
        let title = match &dialog {
            AuthorDialog::Teleport { .. } => "Přesun na souřadnice",
            AuthorDialog::Wait { .. } => "Čekat",
            AuthorDialog::Repeat { .. } => "Počet opakování",
            AuthorDialog::Layer { .. } => "Vrstva",
            AuthorDialog::Event { .. } => "Materiál v čase",
        };
        egui::Window::new(title)
            .id(egui::Id::new("author_dialog"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| match &mut dialog {
                AuthorDialog::Teleport { x, y, z, error } => {
                    ui.label("X / Y / Z");
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(x).desired_width(72.0));
                        ui.add(egui::TextEdit::singleline(y).desired_width(72.0));
                        ui.add(egui::TextEdit::singleline(z).desired_width(72.0));
                    });
                    if let Some(error) = error {
                        ui.label(
                            egui::RichText::new(error.as_str()).color(egui::Color32::DARK_RED),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Přesunout").clicked() {
                            match (
                                text::parse_number(x),
                                text::parse_number(y),
                                text::parse_number(z),
                            ) {
                                (Some(x), Some(y), Some(z)) => {
                                    outcome = DialogOutcome::Teleport(glam::Vec3::new(x, y, z))
                                }
                                _ => *error = Some("Zadejte platná čísla.".to_string()),
                            }
                        }
                        if ui.button("Zrušit").clicked() {
                            outcome = DialogOutcome::Close;
                        }
                    });
                }
                AuthorDialog::Wait { seconds, error } => {
                    ui.horizontal(|ui| {
                        ui.label("Doba (s)");
                        ui.add(egui::TextEdit::singleline(seconds).desired_width(80.0));
                    });
                    if let Some(error) = error {
                        ui.label(
                            egui::RichText::new(error.as_str()).color(egui::Color32::DARK_RED),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Vložit čekání").clicked() {
                            match text::parse_number(seconds) {
                                Some(value) if value >= 0.0 => outcome = DialogOutcome::Wait(value),
                                _ => {
                                    *error =
                                        Some("Zadejte nezápornou dobu v sekundách.".to_string())
                                }
                            }
                        }
                        if ui.button("Zrušit").clicked() {
                            outcome = DialogOutcome::Close;
                        }
                    });
                }
                AuthorDialog::Repeat { count, error } => {
                    ui.label("Počet opakování (celkem)");
                    ui.add(egui::TextEdit::singleline(count).desired_width(80.0));
                    if let Some(error) = error {
                        ui.label(
                            egui::RichText::new(error.as_str()).color(egui::Color32::DARK_RED),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Vložit opakování").clicked() {
                            match count.trim().parse::<usize>() {
                                Ok(value) if value >= 1 => outcome = DialogOutcome::Repeat(value),
                                _ => *error = Some("Zadejte celé číslo od 1.".to_string()),
                            }
                        }
                        if ui.button("Zpět k záznamu").clicked() {
                            outcome = DialogOutcome::Close;
                        }
                    });
                }
                AuthorDialog::Layer { name, error } => {
                    if !layers.is_empty() {
                        ui.horizontal(|ui| {
                            ui.label("Existující");
                            egui::ComboBox::from_id_source("author_layer_pick")
                                .selected_text(name.clone())
                                .show_ui(ui, |ui| {
                                    for candidate in &layers {
                                        if ui
                                            .selectable_label(name == candidate, candidate)
                                            .clicked()
                                        {
                                            *name = candidate.clone();
                                        }
                                    }
                                });
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label("Název");
                        ui.add(egui::TextEdit::singleline(name).desired_width(160.0));
                    });
                    if let Some(error) = error {
                        ui.label(
                            egui::RichText::new(error.as_str()).color(egui::Color32::DARK_RED),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Použít vrstvu").clicked() {
                            let value = name.trim().to_string();
                            if value.is_empty() {
                                *error = Some("Zadejte název vrstvy.".to_string());
                            } else {
                                outcome = DialogOutcome::Layer(value);
                            }
                        }
                        if ui.button("Zrušit").clicked() {
                            outcome = DialogOutcome::Close;
                        }
                    });
                }
                AuthorDialog::Event {
                    mode,
                    magnitude,
                    target,
                    name,
                    material,
                    mode_keys,
                    error,
                } => {
                    ui.label("Kdy");
                    ui.horizontal(|ui| {
                        if ui
                            .selectable_label(*mode == EventMode::At, "V čase")
                            .clicked()
                        {
                            *mode = EventMode::At;
                        }
                        if ui
                            .selectable_label(*mode == EventMode::Before, "Dříve")
                            .clicked()
                        {
                            *mode = EventMode::Before;
                        }
                        if ui
                            .selectable_label(*mode == EventMode::After, "Později")
                            .clicked()
                        {
                            *mode = EventMode::After;
                        }
                    });
                    ui.label(
                        egui::RichText::new("V čase · 1 Dříve · 2 Později")
                            .small()
                            .color(BURGUNDY),
                    );
                    ui.horizontal(|ui| {
                        ui.label(match mode {
                            EventMode::At => "Čas (s)",
                            EventMode::Before => "O kolik dříve (s)",
                            EventMode::After => "O kolik později (s)",
                        });
                        let response =
                            ui.add(egui::TextEdit::singleline(magnitude).desired_width(80.0));
                        if response.has_focus() {
                            *mode_keys = false;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Cíl");
                        let mut selected = *target;
                        egui::ComboBox::from_id_source("author_event_target")
                            .selected_text(target_label(selected))
                            .show_ui(ui, |ui| {
                                for candidate in
                                    [TargetKind::Point, TargetKind::Stroke, TargetKind::Layer]
                                {
                                    if ui
                                        .selectable_label(
                                            selected == candidate,
                                            target_label(candidate),
                                        )
                                        .clicked()
                                    {
                                        selected = candidate;
                                    }
                                }
                            });
                        if selected != *target {
                            let names = match selected {
                                TargetKind::Point => &points,
                                TargetKind::Stroke => &strokes,
                                TargetKind::Layer => &layers,
                            };
                            if let Some(first) = names.first() {
                                *target = selected;
                                *name = first.clone();
                            }
                        }
                    });
                    let names = match *target {
                        TargetKind::Point => &points,
                        TargetKind::Stroke => &strokes,
                        TargetKind::Layer => &layers,
                    };
                    if names.is_empty() {
                        ui.label(
                            egui::RichText::new("Žádný cíl tohoto typu zatím neexistuje.")
                                .color(egui::Color32::DARK_RED),
                        );
                    } else {
                        ui.horizontal(|ui| {
                            ui.label("Název");
                            egui::ComboBox::from_id_source("author_event_name")
                                .selected_text(name.clone())
                                .show_ui(ui, |ui| {
                                    for candidate in names {
                                        if ui
                                            .selectable_label(name == candidate, candidate)
                                            .clicked()
                                        {
                                            *name = candidate.clone();
                                        }
                                    }
                                });
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label("Materiál");
                        material_combo(ui, "author_event_material", &materials, material);
                    });
                    if let Some(error) = error {
                        ui.label(
                            egui::RichText::new(error.as_str()).color(egui::Color32::DARK_RED),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Vložit událost").clicked() {
                            match text::parse_number(magnitude) {
                                Some(value) if value >= 0.0 => {
                                    outcome = DialogOutcome::Event {
                                        mode: *mode,
                                        magnitude: value,
                                        target: *target,
                                        name: name.clone(),
                                        material: material.clone(),
                                    }
                                }
                                _ => {
                                    *error =
                                        Some("Zadejte nezáporný čas, čárku i tečku.".to_string())
                                }
                            }
                        }
                        if ui.button("Zrušit").clicked() {
                            outcome = DialogOutcome::Close;
                        }
                    });
                }
            });

        match outcome {
            DialogOutcome::None => self.author_dialog = Some(dialog),
            DialogOutcome::Close => {
                if matches!(dialog, AuthorDialog::Repeat { .. }) {
                    self.author_status = Some("Záznam vzoru pokračuje.".to_string());
                }
            }
            DialogOutcome::Teleport(position) => match self.author_teleport(position) {
                Ok(()) => self.author_status = Some("Přesunuto na souřadnice.".to_string()),
                Err(message) => {
                    self.author_dialog = Some(dialog);
                    self.dialog_error(message);
                }
            },
            DialogOutcome::Wait(seconds) => {
                let _ = self.author_insert(vec![Command::Wait { seconds }]);
                if self.author_capture.is_none() {
                    self.author_pose = self.timeline.end_pose();
                }
            }
            DialogOutcome::Repeat(count) => self.author_finish_recording(count),
            DialogOutcome::Layer(name) => {
                let _ = self.author_insert(vec![Command::Layer { name }]);
            }
            DialogOutcome::Event {
                mode,
                magnitude,
                target,
                name,
                material,
            } => {
                let command = authoring::material_event(mode, magnitude, target, &name, &material);
                let _ = self.author_insert(vec![command]);
            }
        }
    }
}

fn palette_button(ui: &mut egui::Ui, label: &str, hint: &str) -> bool {
    ui.add(egui::Button::new(label).min_size(egui::vec2(92.0, 40.0)))
        .on_hover_text(hint)
        .clicked()
}

fn direction_label(direction: Direction) -> &'static str {
    match direction {
        Direction::Forward => "Dopředu",
        Direction::Up => "Nahoru",
        Direction::Down => "Dolů",
    }
}

fn target_label(kind: TargetKind) -> &'static str {
    match kind {
        TargetKind::Point => "Bod",
        TargetKind::Stroke => "Tah",
        TargetKind::Layer => "Vrstva",
    }
}

fn command_name(command: &Command) -> String {
    match command {
        Command::Layer { name }
        | Command::Point { name, .. }
        | Command::BeginStroke { name, .. }
        | Command::Event { name, .. } => name.clone(),
        _ => String::new(),
    }
}

fn tile_text(command: &Command) -> String {
    match command {
        Command::Layer { name } => format!("Vrstva · {name}"),
        Command::Goto { x, y, z } => format!(
            "Přesun na · {} · {} · {}",
            text::decimal(*x),
            text::decimal(*y),
            text::decimal(*z)
        ),
        Command::Point { name, material } => format!("Bod · {name} · {material}"),
        Command::BeginStroke { name, material } => format!("Tah · {name} · {material}"),
        Command::EndStroke => "Tah · konec".to_string(),
        Command::Move {
            direction,
            distance,
            duration,
        } => format!(
            "Pohyb {} · {} za {}",
            direction_label(*direction).to_lowercase(),
            text::decimal(*distance),
            text::seconds(*duration)
        ),
        Command::Yaw { degrees } => format!("Otočení · {}°", text::decimal(*degrees)),
        Command::Pitch { degrees } => format!("Náklon · {}°", text::decimal(*degrees)),
        Command::Wait { seconds } => format!("Čekat · {}", text::seconds(*seconds)),
        Command::Repeat { count, .. } => format!("Opakovat · {count}×"),
        Command::Event {
            timing,
            seconds,
            target,
            name,
            material,
        } => {
            let when = match timing {
                EventTiming::At => format!("v čase {}", text::seconds(*seconds)),
                EventTiming::Offset if *seconds < 0.0 => {
                    format!("o {} dříve", text::seconds(seconds.abs()))
                }
                EventTiming::Offset => format!("o {} později", text::seconds(*seconds)),
            };
            format!(
                "Událost · {when} → {} {name} · {material}",
                target_label(*target).to_lowercase()
            )
        }
    }
}

#[derive(Default)]
struct TileDraft {
    action: Option<TileAction>,
}

fn draw_tile_tree(
    ui: &mut egui::Ui,
    statements: &[dsl::Statement],
    prefix: &mut Vec<usize>,
    selected: &Option<Vec<usize>>,
    active_span: Option<SourceSpan>,
    draft: &mut TileDraft,
) {
    let mut index = 0;
    while index < statements.len() {
        let statement = &statements[index];
        prefix.push(index);
        let path = prefix.clone();
        match &statement.command {
            Command::EndStroke => {}
            Command::BeginStroke { .. } => {
                draw_tile_row(
                    ui,
                    &path,
                    &tile_text(&statement.command),
                    statement.span,
                    selected,
                    active_span,
                    0.0,
                    draft,
                );
                let mut child = index + 1;
                while child < statements.len() {
                    if matches!(statements[child].command, Command::EndStroke) {
                        break;
                    }
                    let mut child_path = prefix.clone();
                    child_path.push(child);
                    draw_tile_row(
                        ui,
                        &child_path,
                        &tile_text(&statements[child].command),
                        statements[child].span,
                        selected,
                        active_span,
                        18.0,
                        draft,
                    );
                    child += 1;
                }
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    if ui.small_button("+ Přidat pohyb").clicked() {
                        draft.action = Some(TileAction::AddChild(
                            path.clone(),
                            Command::Move {
                                direction: Direction::Down,
                                distance: 1.0,
                                duration: 1.0,
                            },
                        ));
                    }
                });
            }
            Command::Repeat { count, body } => {
                draw_tile_row(
                    ui,
                    &path,
                    &format!("Opakovat · {count}×"),
                    statement.span,
                    selected,
                    active_span,
                    0.0,
                    draft,
                );
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    if ui.small_button("+ Přidat krok").clicked() {
                        draft.action = Some(TileAction::AddChild(
                            path.clone(),
                            Command::Wait { seconds: 1.0 },
                        ));
                    }
                });
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        let mut child_prefix = prefix.clone();
                        draw_tile_tree(ui, body, &mut child_prefix, selected, active_span, draft);
                    });
                });
            }
            _ => draw_tile_row(
                ui,
                &path,
                &tile_text(&statement.command),
                statement.span,
                selected,
                active_span,
                0.0,
                draft,
            ),
        }
        prefix.pop();
        index += 1;
    }
}

fn draw_tile_row(
    ui: &mut egui::Ui,
    path: &[usize],
    label: &str,
    span: SourceSpan,
    selected: &Option<Vec<usize>>,
    active_span: Option<SourceSpan>,
    indent: f32,
    draft: &mut TileDraft,
) {
    ui.horizontal(|ui| {
        ui.add_space(indent);
        let is_selected = selected
            .as_ref()
            .is_some_and(|selected_path| selected_path.as_slice() == path);
        let is_active = active_span == Some(span);
        let fill = if is_selected {
            SKY_BLUE
        } else if is_active {
            egui::Color32::from_rgb(205, 232, 250)
        } else {
            egui::Color32::from_gray(238)
        };
        let width = (ui.available_width() - 86.0).max(120.0);
        let button = egui::Button::new(egui::RichText::new(label).color(BURGUNDY))
            .fill(fill)
            .min_size(egui::vec2(width, 28.0));
        if ui.add(button).clicked() {
            draft.action = Some(TileAction::Select(path.to_vec(), span));
        }
        if ui.small_button("↑").clicked() {
            draft.action = Some(TileAction::MoveUp(path.to_vec()));
        }
        if ui.small_button("↓").clicked() {
            draft.action = Some(TileAction::MoveDown(path.to_vec()));
        }
        if ui.small_button("−").clicked() {
            draft.action = Some(TileAction::Delete(path.to_vec()));
        }
    });
}

fn material_combo(ui: &mut egui::Ui, id: &str, materials: &[String], value: &mut String) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_source(id)
        .selected_text(value.clone())
        .show_ui(ui, |ui| {
            for material in materials {
                if ui.selectable_label(value == material, material).clicked() {
                    *value = material.clone();
                    changed = true;
                }
            }
        });
    changed
}

fn next_boundary(boundaries: &[f32], time: f32) -> Option<f32> {
    boundaries
        .iter()
        .copied()
        .filter(|boundary| *boundary > time)
        .min_by(f32::total_cmp)
}

fn byte_index(source: &str, char_index: usize) -> usize {
    source
        .char_indices()
        .nth(char_index)
        .map(|(index, _)| index)
        .unwrap_or(source.len())
}
fn main() {
    let event_loop = EventLoop::new().unwrap();
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App::new();
    event_loop.run_app(&mut app).unwrap();
}

#[cfg(test)]
mod tests {
    use super::{
        next_boundary, source_span_char_range, timeline_ruler_x, App, InsertMode, PaletteTile,
    };
    use wisp_shader_creator::dsl::{Command, Direction, SourceSpan};
    use wisp_shader_creator::program::Project;
    use wisp_shader_creator::timeline::evaluate;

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
    fn app_initializes_without_a_gpu_window() {
        let app = App::new();

        assert!(app.window.is_none());
        assert!(app.renderer.is_none());
        assert_eq!(app.timeline.scene_end(), 5.0);
    }

    #[test]
    fn viewport_does_not_occupy_the_inspector_space() {
        let mut app = App::new();
        let context = app.context.clone();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 700.0),
            )),
            ..Default::default()
        };

        let _ = context.run(raw_input, |ctx| app.ui(ctx));
        let viewport = app.viewport_rect.expect("viewport must be allocated");

        assert!(
            viewport.right() < 1000.0 - 200.0,
            "viewport overlaps the right inspector: {viewport:?}"
        );
    }

    #[test]
    fn step_advances_to_the_next_distinct_boundary_without_an_epsilon() {
        assert_eq!(next_boundary(&[0.0, 0.00005, 1.0], 0.0), Some(0.00005));
        assert_eq!(next_boundary(&[0.0, 1.0], 0.5), Some(1.0));
        assert_eq!(next_boundary(&[0.0, 1.0], 1.0), None);
    }

    #[test]
    fn rejected_tile_action_keeps_the_program_and_leaves_the_editor_usable() {
        let mut app = App::new();
        app.set_project(Project::empty());
        app.selected_tile = Some(vec![0]);
        app.insert_mode = InsertMode::Inside;

        app.insert_commands(vec![Command::Wait { seconds: 1.0 }]);

        assert!(app.tile_action_error.is_some());
        assert_eq!(app.project.source, "");
        assert!(!app.editor_model.has_invalid_draft());
        app.insert_mode = InsertMode::End;
        app.palette_click(PaletteTile::Wait);
        assert!(!app.project.source.is_empty());
    }

    #[test]
    fn new_project_starts_empty_with_standard_materials() {
        let mut app = App::new();
        app.set_project(Project::empty());

        assert_eq!(app.project.name, "Nový projekt");
        assert_eq!(app.project.source, "");
        assert_eq!(app.scene_time, 0.0);
        assert!(!app.playing);
        assert!(app.selected_tile.is_none());
        assert!(app.source_draft_error.is_none());
        assert_eq!(app.project.materials.len(), 3);
    }

    #[test]
    fn stale_source_spans_never_panic_on_shorter_text() {
        let selection = source_span_char_range(
            "WAIT 1",
            SourceSpan {
                start: 40,
                end: 90,
                line: 9,
                column: 1,
            },
        );

        assert_eq!(selection.primary.index, 6);
    }

    #[test]
    fn late_spark_builds_through_palette_actions_without_typing_dsl() {
        use wisp_shader_creator::dsl::{Direction, EventTiming, TargetKind};
        use wisp_shader_creator::timeline::evaluate;

        let mut app = App::new();
        app.set_project(Project::empty());
        app.insert_mode = InsertMode::End;

        app.palette_click(PaletteTile::Layer);
        app.rename_target(TargetKind::Layer, "vrstva", "ink");

        app.palette_click(PaletteTile::Goto);
        let goto_path = app.selected_tile.clone().unwrap();
        app.edit_tile_command(
            &goto_path,
            Command::Goto {
                x: 0.0,
                y: 0.0,
                z: 8.0,
            },
        );

        app.palette_click(PaletteTile::Point);

        app.palette_click(PaletteTile::Stroke);
        let stroke_path = app.selected_tile.clone().unwrap();
        app.insert_mode = InsertMode::Inside;
        app.palette_click(PaletteTile::Move);
        let move_path = app.selected_tile.clone().unwrap();
        app.edit_tile_command(
            &move_path,
            Command::Move {
                direction: Direction::Down,
                distance: 10.0,
                duration: 2.0,
            },
        );

        app.selected_tile = Some(stroke_path);
        app.insert_mode = InsertMode::After;
        app.palette_click(PaletteTile::Event);
        let relative_path = app.selected_tile.clone().unwrap();
        app.edit_tile_command(
            &relative_path,
            Command::Event {
                timing: EventTiming::Offset,
                seconds: -1.5,
                target: TargetKind::Point,
                name: "origin".to_string(),
                material: "pink".to_string(),
            },
        );

        app.palette_click(PaletteTile::Event);
        let absolute_path = app.selected_tile.clone().unwrap();
        app.edit_tile_command(
            &absolute_path,
            Command::Event {
                timing: EventTiming::At,
                seconds: 1.5,
                target: TargetKind::Stroke,
                name: "ribbon".to_string(),
                material: "pulse".to_string(),
            },
        );

        app.palette_click(PaletteTile::Wait);
        let wait_path = app.selected_tile.clone().unwrap();
        app.edit_tile_command(&wait_path, Command::Wait { seconds: 3.0 });

        assert!(
            app.tile_action_error.is_none(),
            "{:?}",
            app.tile_action_error
        );
        assert_eq!(app.timeline.scene_end(), 5.0);

        let at_zero = evaluate(&app.timeline, 0.0);
        assert_eq!(at_zero.wisp, glam::Vec3::new(0.0, 0.0, 8.0));
        assert_eq!(at_zero.point_material("origin"), "cyan");

        let quarter = evaluate(&app.timeline, 0.25);
        assert!((quarter.wisp.z - 6.75).abs() < 1e-4);
        assert_eq!(quarter.point_material("origin"), "cyan");
        assert_eq!(quarter.strokes[0].vertices.len(), 2);
        assert!((quarter.strokes[0].vertices[1].position.z - 6.75).abs() < 1e-4);

        let half = evaluate(&app.timeline, 0.5);
        assert!((half.wisp.z - 5.5).abs() < 1e-4);
        assert_eq!(half.point_material("origin"), "pink");

        let one_half = evaluate(&app.timeline, 1.5);
        assert!((one_half.wisp.z - 0.5).abs() < 1e-4);
        assert_eq!(one_half.stroke_material("ribbon"), "pulse");
        assert_eq!(one_half.point_material("origin"), "pink");

        let end = evaluate(&app.timeline, 2.0);
        assert!((end.wisp.z + 2.0).abs() < 1e-4);

        let rewound = evaluate(&app.timeline, 0.25);
        assert_eq!(rewound.point_material("origin"), "cyan");
    }

    fn tap(app: &mut App, key: egui::Key) {
        app.author_press(key);
        app.advance_authoring(0.02);
        app.author_release(key);
    }

    #[test]
    fn tab_point_and_space_trail_create_independent_objects() {
        let mut app = App::new();
        app.set_project(Project::empty());

        app.author_press(egui::Key::Tab);
        app.author_press(egui::Key::Space);
        tap(&mut app, egui::Key::W);
        app.author_press(egui::Key::Space);

        let commands: Vec<Command> = app
            .editor_model
            .program()
            .statements
            .iter()
            .map(|statement| statement.command.clone())
            .collect();
        assert!(matches!(commands[0], Command::Point { .. }));
        assert!(matches!(commands[1], Command::BeginStroke { .. }));
        assert!(matches!(
            commands[2],
            Command::Move {
                direction: Direction::Forward,
                ..
            }
        ));
        assert!(matches!(commands[3], Command::EndStroke));
        assert_eq!(commands.len(), 4, "a point is not the start of a trail");

        let before = evaluate(&app.timeline, app.timeline.scene_end());
        let stroke_material = before.strokes[0].material.clone();
        let point_name = match &commands[0] {
            Command::Point { name, .. } => name.clone(),
            _ => unreachable!(),
        };
        app.edit_tile_command(
            &[0],
            Command::Point {
                name: point_name.clone(),
                material: "pink".to_string(),
            },
        );
        let after = evaluate(&app.timeline, app.timeline.scene_end());
        assert_eq!(after.point_material(&point_name), "pink");
        assert_eq!(after.strokes[0].material, stroke_material);
    }

    #[test]
    fn recorded_keyboard_pattern_becomes_one_repeat_block_without_an_extra_pass() {
        let mut app = App::new();
        app.set_project(Project::empty());

        app.author_press(egui::Key::Space);
        app.author_press(egui::Key::R);
        tap(&mut app, egui::Key::W);
        app.author_press(egui::Key::A);
        tap(&mut app, egui::Key::O);
        app.author_press(egui::Key::R);
        app.author_finish_recording(12);
        app.author_press(egui::Key::Space);

        let statements = &app.editor_model.program().statements;
        assert_eq!(statements.len(), 3, "one stroke and one repeat block");
        assert!(matches!(statements[0].command, Command::BeginStroke { .. }));
        assert!(matches!(statements[2].command, Command::EndStroke));
        let Command::Repeat { count, body } = &statements[1].command else {
            panic!("expected REPEAT, got {:?}", statements[1].command);
        };
        assert_eq!(*count, 12);
        assert_eq!(body.len(), 3);
        assert!(matches!(
            body[0].command,
            Command::Move {
                direction: Direction::Forward,
                ..
            }
        ));
        assert!(
            matches!(body[1].command, Command::Yaw { degrees } if (degrees - 15.0).abs() < 1e-4)
        );
        assert!(matches!(
            body[2].command,
            Command::Move {
                direction: Direction::Up,
                ..
            }
        ));
    }

    #[test]
    fn teleport_is_refused_inside_a_trail_and_leaves_it_untouched() {
        let mut app = App::new();
        app.set_project(Project::empty());
        app.author_press(egui::Key::Space);
        let before = app.project.source.clone();

        assert!(app.author_teleport(glam::Vec3::new(1.0, 2.0, 3.0)).is_err());
        assert_eq!(app.project.source, before);
    }

    #[test]
    fn leaving_first_person_restores_the_orbit_camera_and_toggle() {
        let mut app = App::new();
        app.camera.yaw = 1.234;
        app.camera.pitch = 0.5;
        app.authoring_enabled = false;

        app.enter_flight();
        assert!(app.flying);
        assert!(app.authoring_enabled);
        app.exit_flight();

        assert!(!app.flying);
        assert!(!app.authoring_enabled);
        assert_eq!(app.camera.yaw, 1.234);
        assert_eq!(app.camera.pitch, 0.5);
    }

    #[test]
    fn mouse_steering_is_inverted_and_turning_without_w_does_not_translate() {
        let mut app = App::new();
        app.set_project(Project::empty());
        app.enter_flight();
        app.start_steering();
        app.raw_mouse = glam::Vec2::new(0.0, 40.0);
        app.advance_authoring(0.1);
        assert!(
            app.author_pose.heading.z > 0.0,
            "pulling the mouse toward the user must raise the nose"
        );
        app.stop_steering();
        assert!(app.editor_model.program().statements.iter().any(
            |statement| matches!(statement.command, Command::Pitch { degrees } if degrees > 0.0)
        ));

        let mut turn_only = App::new();
        turn_only.set_project(Project::empty());
        turn_only.enter_flight();
        let start = turn_only.author_pose.position;
        turn_only.start_steering();
        turn_only.raw_mouse = glam::Vec2::new(30.0, 0.0);
        turn_only.advance_authoring(0.1);
        turn_only.stop_steering();
        assert!(turn_only.author_pose.position.distance(start) < 1e-5);
        assert!(turn_only.author_pose.heading.dot(glam::Vec3::Y) < 0.999);
    }

    #[test]
    fn keyboard_arrows_keep_nose_up_and_nose_down() {
        let mut app = App::new();
        app.set_project(Project::empty());
        app.author_press(egui::Key::ArrowUp);
        assert!(app.author_pose.heading.z > 0.0);
        app.author_press(egui::Key::ArrowDown);
        assert!(app.author_pose.heading.z.abs() < 1e-4);
    }

    #[test]
    fn held_translation_key_owns_the_movement_until_release() {
        let mut app = App::new();
        app.set_project(Project::empty());
        app.author_press(egui::Key::W);
        app.author_press(egui::Key::O);
        app.advance_authoring(0.1);
        app.author_release(egui::Key::O);
        app.author_release(egui::Key::W);

        let commands = &app.editor_model.program().statements;
        assert_eq!(commands.len(), 1);
        assert!(matches!(
            commands[0].command,
            Command::Move {
                direction: Direction::Forward,
                ..
            }
        ));
    }

    #[test]
    fn a_long_straight_hold_is_one_movement_command() {
        let mut app = App::new();
        app.set_project(Project::empty());
        app.author_press(egui::Key::W);
        for _ in 0..20 {
            app.advance_authoring(0.1);
        }
        app.author_release(egui::Key::W);

        let statements = &app.editor_model.program().statements;
        assert_eq!(statements.len(), 1);
        match statements[0].command {
            Command::Move {
                distance, duration, ..
            } => {
                assert!((distance - 2.0).abs() < 1e-4);
                assert!((duration - 2.0).abs() < 1e-4);
            }
            ref other => panic!("expected one movement, got {other:?}"),
        }
    }

    #[test]
    fn canceling_a_gesture_restores_the_starting_pose_without_editing_the_program() {
        let mut app = App::new();
        app.set_project(Project::empty());
        app.enter_flight();
        let start = app.author_pose;
        app.author_press(egui::Key::W);
        app.advance_authoring(0.8);
        assert!(app.author_pose.position.distance(start.position) > 0.5);

        app.cancel_gesture();
        app.author_release(egui::Key::W);

        assert!(app.project.source.is_empty());
        assert_eq!(app.author_pose.position, start.position);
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
