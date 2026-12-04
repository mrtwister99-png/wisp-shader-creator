use glam::Vec3;
use std::path::{Path, PathBuf};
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
use wisp_shader_creator::effect;
use wisp_shader_creator::history::{DocumentSnapshot, History};
use wisp_shader_creator::material::{self, MaterialDiagnostic, MaterialRegistry, MaterialRule};
use wisp_shader_creator::persist::{self, PendingAction, SaveOutcome};
use wisp_shader_creator::program::{CameraSettings, Project};
use wisp_shader_creator::renderer::Renderer;
use wisp_shader_creator::text;
use wisp_shader_creator::timeline::{
    compile_source, evaluate, explain_event_order_error, Pose, Timeline,
};
use wisp_shader_creator::viewport::{
    Camera, ViewBasis, LOOK_RADIANS_PER_PIXEL, MAX_CAMERA_DISTANCE, MAX_CAMERA_PITCH,
    MAX_LOOK_PITCH, MIN_CAMERA_DISTANCE, MIN_CAMERA_PITCH,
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

/// A `FLIGHT` block being authored on the shared timeline. The document is
/// untouched until the author finishes.
#[derive(Clone, Debug)]
struct FlightSession {
    name: String,
    layer: String,
    start: f32,
    start_pose: Pose,
    /// Pose after the commands recorded so far.
    pose: Pose,
    idle: f32,
    recording: bool,
    open_stroke: bool,
    entered_flight: bool,
    commands: Vec<Command>,
}

/// What kind of confirmed edit produced a history entry. A burst of typing in
/// one place is one step; a finished flight or an applied material is always
/// its own step.
#[derive(Clone, Debug, PartialEq, Eq)]
enum EditOrigin {
    SourceTyping,
    Tile(String),
    Material(String),
    /// One effect placement, so typing in its fields is one undo step.
    Placement(String),
    Flight,
    Other,
}

impl EditOrigin {
    /// Repeated edits from the same field coalesce, so dragging a number field
    /// or typing does not flood the history with one entry per keystroke.
    fn coalesces(&self, previous: Option<&EditOrigin>) -> bool {
        match self {
            EditOrigin::SourceTyping | EditOrigin::Tile(_) | EditOrigin::Placement(_) => {
                previous == Some(self)
            }
            EditOrigin::Material(_) | EditOrigin::Flight | EditOrigin::Other => false,
        }
    }
}

/// A flight bar being dragged along the timeline. Nothing is written until the
/// author releases the mouse, and `Escape` drops the proposal.
#[derive(Clone, Debug)]
struct FlightDrag {
    /// Row identity: the flight name, or `effect#placement/flight`.
    key: String,
    origin_start: f32,
    proposed_start: f32,
    /// Pixels between the pointer and the bar's left edge when the drag began,
    /// so the bar never jumps under the cursor.
    grab_offset: f32,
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
    pending_action: Option<PendingAction>,
    pending_action_error: Option<String>,
    exit_requested: bool,
    project_path: Option<PathBuf>,
    history: History,
    saved_document: DocumentSnapshot,
    last_edit_origin: Option<EditOrigin>,
    flight_drag: Option<FlightDrag>,
    /// Flights picked for the next effect, in click order.
    selected_flights: Vec<String>,
    effect_name: String,
    effect_origin: [String; 3],
    effect_error: Option<String>,
    /// The time range the ruler shows. It is separate from the end of the
    /// content, so a flight can be dragged past the last command.
    timeline_view_end: f32,
    material_new_open: bool,
    material_new_name: String,
    material_new_error: Option<String>,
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
    author_preview: Option<Timeline>,
    flight_session: Option<FlightSession>,
    flight_layer: String,
    author_dialog: Option<AuthorDialog>,
    author_status: Option<String>,
    author_saved_camera: Option<Camera>,
    author_saved_enabled: bool,
    author_keys_down: std::collections::HashSet<egui::Key>,
    held_translation: Option<egui::Key>,
    steering: bool,
    looking: bool,
    look: glam::Vec2,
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
        let saved_document = DocumentSnapshot {
            source: project.source.clone(),
            materials: project.materials.clone(),
        };
        let history = History::new(saved_document.clone());
        let timeline_view_end = default_view_end(timeline.scene_end());
        let material_new_name = material::unique_material_name(
            project.materials.iter().map(|rule| rule.name.as_str()),
            "novy_material",
        );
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
            pending_action: None,
            pending_action_error: None,
            exit_requested: false,
            project_path: None,
            history,
            saved_document,
            last_edit_origin: None,
            flight_drag: None,
            selected_flights: Vec::new(),
            effect_name: "efekt".to_string(),
            effect_origin: ["0".to_string(), "0".to_string(), "0".to_string()],
            effect_error: None,
            timeline_view_end,
            material_new_open: false,
            material_new_name,
            material_new_error: None,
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
            author_preview: None,
            flight_session: None,
            flight_layer: String::new(),
            author_dialog: None,
            author_status: None,
            author_saved_camera: None,
            author_saved_enabled: false,
            author_keys_down: std::collections::HashSet::new(),
            held_translation: None,
            steering: false,
            looking: false,
            look: glam::Vec2::ZERO,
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

    /// Replaces the open scene. A project that does not validate leaves the
    /// current scene untouched and reports the reason.
    fn set_project(&mut self, project: Project) {
        let _ = self.try_set_project(project);
    }

    fn try_set_project(&mut self, project: Project) -> Result<(), String> {
        if project.version != 1 {
            let message = format!("Unsupported project version: {}", project.version);
            self.project_io_error = Some(message.clone());
            return Err(message);
        }
        if let Err(error) = project.camera.validate() {
            self.project_io_error = Some(error.clone());
            return Err(error);
        }
        let material_registry = match MaterialRegistry::from_rules(&project.materials) {
            Ok(registry) => registry,
            Err(diagnostics) => {
                let message = diagnostics
                    .into_iter()
                    .map(|diagnostic| diagnostic.message)
                    .collect::<Vec<_>>()
                    .join("\n");
                self.project_io_error = Some(message.clone());
                return Err(message);
            }
        };
        let editor_model = match EditorModel::from_source(&project.source) {
            Ok(editor) => editor,
            Err(diagnostics) => {
                let message = diagnostics
                    .into_iter()
                    .map(|diagnostic| diagnostic.to_string())
                    .collect::<Vec<_>>()
                    .join("\n");
                self.project_io_error = Some(message.clone());
                return Err(message);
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
                self.pending_action = None;
                self.pending_action_error = None;
                self.flight_drag = None;
                self.selected_flights.clear();
                self.effect_error = None;
                self.effect_name = effect::unique_effect_name(
                    self.editor_model.effect_names().iter().map(String::as_str),
                    "efekt",
                );
                self.effect_origin = ["0".to_string(), "0".to_string(), "0".to_string()];
                self.timeline_view_end = default_view_end(self.timeline.scene_end());
                self.material_new_open = false;
                self.material_new_error = None;
                self.last_edit_origin = None;
                self.saved_document = DocumentSnapshot {
                    source: self.project.source.clone(),
                    materials: self.project.materials.clone(),
                };
                self.history.reset(self.saved_document.clone());
                self.material_new_name = material::unique_material_name(
                    self.project.materials.iter().map(|rule| rule.name.as_str()),
                    "novy_material",
                );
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
                self.author_preview = None;
                self.flight_session = None;
                self.flight_layer.clear();
                self.author_dialog = None;
                self.author_status = None;
                self.author_saved_camera = None;
                self.held_translation = None;
                self.author_keys_down.clear();
                self.frame_drawing();
                Ok(())
            }
            Err(error) => {
                self.source_draft_error = Some(error.clone());
                Err(error)
            }
        }
    }

    /// The document as history and the file format see it: source plus the
    /// confirmed material rules. Drafts, camera and playhead are not part of it.
    fn snapshot(&self) -> DocumentSnapshot {
        DocumentSnapshot {
            source: self.project.source.clone(),
            materials: self.project.materials.clone(),
        }
    }

    fn refresh_dirty(&mut self) {
        self.dirty = self.snapshot() != self.saved_document;
    }

    /// True when something would be lost by discarding the document: confirmed
    /// edits, a material draft that is not applied, or an unfinished flight.
    fn has_unsaved_work(&self) -> bool {
        self.dirty
            || self.flight_session.is_some()
            || self.material_drafts.iter().any(|(name, draft)| {
                self.committed_material(name)
                    .is_some_and(|rule| rule != draft.as_str())
            })
    }

    fn committed_material(&self, name: &str) -> Option<&str> {
        self.project
            .materials
            .iter()
            .find(|rule| rule.name == name)
            .map(|rule| rule.source.as_str())
    }

    /// Records one confirmed document state. Edits inside one field coalesce so
    /// typing or dragging a number is a single undo step.
    fn record_edit(&mut self, origin: EditOrigin) {
        let snapshot = self.snapshot();
        if origin.coalesces(self.last_edit_origin.as_ref()) {
            self.history.replace_current(snapshot);
        } else {
            self.history.push(snapshot);
        }
        self.last_edit_origin = Some(origin);
        self.refresh_dirty();
    }

    fn undo(&mut self) -> bool {
        let Some(snapshot) = self.history.undo().cloned() else {
            return false;
        };
        self.apply_document(&snapshot);
        true
    }

    fn redo(&mut self) -> bool {
        let Some(snapshot) = self.history.redo().cloned() else {
            return false;
        };
        self.apply_document(&snapshot);
        true
    }

    /// Restores a whole document from history. It never touches the camera or
    /// the playhead, and a snapshot that no longer compiles is refused.
    fn apply_document(&mut self, snapshot: &DocumentSnapshot) {
        let mut project = self.project.clone();
        project.source = snapshot.source.clone();
        project.materials = snapshot.materials.clone();
        let mut editor_model = match EditorModel::from_source(&project.source) {
            Ok(editor) => editor,
            Err(diagnostics) => {
                self.tile_action_error = Some(
                    diagnostics
                        .into_iter()
                        .map(|diagnostic| diagnostic.to_string())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                return;
            }
        };
        editor_model.revert_draft();
        let timeline = match compile_source(&project.source) {
            Ok(timeline) => timeline,
            Err(error) => {
                self.tile_action_error = Some(error);
                return;
            }
        };
        let material_registry = match MaterialRegistry::from_rules(&project.materials) {
            Ok(registry) => registry,
            Err(diagnostics) => {
                self.tile_action_error = Some(
                    diagnostics
                        .into_iter()
                        .map(|diagnostic| diagnostic.message)
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                return;
            }
        };
        self.project = project;
        self.draft_source = self.project.source.clone();
        self.material_registry = material_registry;
        self.material_drafts = self
            .project
            .materials
            .iter()
            .map(|rule| (rule.name.clone(), rule.source.clone()))
            .collect();
        self.material_errors.clear();
        self.editor_model = editor_model;
        self.timeline = timeline;
        self.scene_time = self.scene_time.min(self.timeline.scene_end());
        self.selected_tile = None;
        self.pending_source_selection = None;
        self.number_buffers.clear();
        self.name_buffers.clear();
        self.source_draft_error = None;
        self.tile_action_error = None;
        self.last_edit_origin = None;
        self.refresh_dirty();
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
        let _ = self.try_edit_tile_command(path, command, EditOrigin::Tile(format!("{path:?}")));
    }

    fn try_edit_tile_command(
        &mut self,
        path: &[usize],
        command: Command,
        origin: EditOrigin,
    ) -> Result<(), String> {
        if self.editor_model.has_invalid_draft() {
            let message =
                "Zdrojový kód obsahuje neplatný návrh, úpravy karet jsou pozastaveny.".to_string();
            self.tile_action_error = Some(message.clone());
            return Err(message);
        }
        let mut editor = self.editor_model.clone();
        match editor.edit_command(path, command) {
            Ok(()) => self.commit_editor_model_with(editor, Some(path.to_vec()), origin),
            Err(error) => {
                let message = editor_error_message(error);
                self.tile_action_error = Some(message.clone());
                Err(message)
            }
        }
    }

    fn commit_editor_model(&mut self, editor: EditorModel, selection: Option<Vec<usize>>) {
        let origin = match &selection {
            Some(path) => EditOrigin::Tile(format!("{path:?}")),
            None => EditOrigin::Other,
        };
        let _ = self.commit_editor_model_with(editor, selection, origin);
    }

    fn commit_editor_model_with(
        &mut self,
        editor: EditorModel,
        selection: Option<Vec<usize>>,
        origin: EditOrigin,
    ) -> Result<(), String> {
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
                self.selected_tile = selection;
                self.pending_source_selection = selection_span;
                self.number_buffers.clear();
                self.name_buffers.clear();
                self.record_edit(origin);
                self.sync_timeline_view();
                Ok(())
            }
            Err(error) => {
                // The rejected action leaves the valid program untouched, and an
                // event that would run before its target gets a Czech reason.
                let message = explain_event_order_error(&error)
                    .unwrap_or_else(|| format!("Program nejde sestavit:\n{error}"));
                self.tile_action_error = Some(message.clone());
                Err(message)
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
                self.record_edit(EditOrigin::SourceTyping);
                self.sync_timeline_view();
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

/// Time range a fresh ruler shows: the content plus room behind it, so a flight
/// can be dragged past the last command without the range already ending.
fn default_view_end(scene_end: f32) -> f32 {
    let scene_end = scene_end.max(0.0);
    scene_end + (scene_end * 0.25).max(1.0)
}

fn timeline_ruler_x(rect: egui::Rect, time: f32, view_end: f32) -> f32 {
    let ruler_end = view_end.max(f32::EPSILON);
    rect.left() + time.clamp(0.0, view_end) / ruler_end * rect.width()
}

fn timeline_ruler_time(rect: egui::Rect, x: f32, view_end: f32) -> f32 {
    if !x.is_finite() || !view_end.is_finite() || rect.width() <= 0.0 {
        return 0.0;
    }
    ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) * view_end.max(0.0)
}

/// Mapping for a flight drag: it is the same linear map as the ruler, so the
/// grabbed point stays exactly under the pointer while the range grows, and it
/// deliberately allows a time past `view_end`.
fn timeline_drag_time(rect: egui::Rect, x: f32, view_end: f32) -> f32 {
    if !x.is_finite() || !view_end.is_finite() || rect.width() <= 0.0 {
        return 0.0;
    }
    (((x - rect.left()) / rect.width()).max(0.0) * view_end.max(0.0)).clamp(0.0, 3600.0)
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
            WindowEvent::CloseRequested => {
                // Unsaved work is never dropped silently: ask first and exit
                // from `about_to_wait` once the author decided.
                if self.has_unsaved_work() {
                    self.pending_action_error = None;
                    self.pending_action = Some(PendingAction::Quit);
                } else {
                    event_loop.exit();
                }
            }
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
                    self.handle_focus_lost();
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
                if self.flight_owns_keyboard() {
                    // The shared clock runs while the flight is recorded, so the
                    // original scene plays along with the author.
                    self.scene_time += delta;
                } else if self.playing {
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
                let render_view = self.view_basis();
                let active_timeline = if self.flying {
                    self.author_preview.as_ref().unwrap_or(&self.timeline)
                } else {
                    &self.timeline
                };
                // A timed flight renders every visible layer at the shared
                // global time, so the future of the scene stays invisible.
                let scene_time = if self.flight_session.is_some() {
                    self.scene_time.min(active_timeline.scene_end())
                } else if self.flying {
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

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.exit_requested {
            event_loop.exit();
            return;
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

impl App {
    fn ui(&mut self, ctx: &egui::Context) {
        self.handle_history_shortcuts(ctx);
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
        self.unsaved_dialog(ctx);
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
                        self.request_action(PendingAction::NewProject);
                    }
                    if ui.button("Otevřít…").clicked() {
                        self.request_action(PendingAction::OpenProject);
                    }
                    if ui.button("Uložit").clicked() {
                        self.save_project(false);
                    }
                    if ui.button("Uložit jako…").clicked() {
                        self.save_project(true);
                    }
                    ui.separator();
                    if ui
                        .add_enabled(self.history.can_undo(), egui::Button::new("Zpět"))
                        .on_hover_text("Vrátí poslední potvrzenou úpravu (Ctrl+Z).")
                        .clicked()
                    {
                        self.undo();
                    }
                    if ui
                        .add_enabled(self.history.can_redo(), egui::Button::new("Znovu"))
                        .on_hover_text("Znovu provede vrácenou úpravu (Ctrl+Shift+Z).")
                        .clicked()
                    {
                        self.redo();
                    }
                    ui.separator();
                    if ui.button("The Late Spark").clicked() {
                        self.request_action(PendingAction::LoadSample(Project::late_spark()));
                    }
                    if ui.button("Neon Helix").clicked() {
                        self.request_action(PendingAction::LoadSample(Project::neon_helix()));
                    }
                    if ui.button("Kouzlo · spirála a jiskra").clicked() {
                        self.request_action(PendingAction::LoadSample(
                            Project::spiral_and_spark_effect(),
                        ));
                    }
                    if self.dirty {
                        ui.label(
                            egui::RichText::new("Neuložené změny")
                                .small()
                                .color(BURGUNDY),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let active = self
                            .project_path
                            .as_ref()
                            .map(|path| path.display().to_string())
                            .unwrap_or_else(|| "Neuložený soubor".to_string());
                        ui.label(egui::RichText::new(active).small());
                        if let Some(error) = &self.project_io_error {
                            ui.label(
                                egui::RichText::new(error.as_str()).color(egui::Color32::DARK_RED),
                            );
                        }
                    });
                });
            });
    }

    fn choose_save_path(&self, suggested: &str) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Uložit projekt")
            .set_file_name(suggested)
            .add_filter("Wisp projekt", &["json"])
            .save_file()
    }

    fn choose_open_path(&self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Otevřít projekt")
            .add_filter("Wisp projekt", &["json"])
            .pick_file()
    }

    /// Saves the project. The active file is updated only after a successful
    /// write; a cancelled dialog changes nothing and is not an error.
    fn save_project(&mut self, save_as: bool) -> bool {
        let mut project = self.project.clone();
        project.camera = self.camera_settings();
        let suggested = persist::suggested_file_name(&project, self.project_path.as_deref());
        let current = self.project_path.clone();
        let outcome = persist::save_with_path_choice(
            &project,
            current.as_deref(),
            save_as,
            &suggested,
            |suggested| self.choose_save_path(suggested),
        );
        match outcome {
            SaveOutcome::Saved(path) => {
                self.apply_saved(project, path);
                true
            }
            SaveOutcome::Cancelled => false,
            SaveOutcome::Failed(error) => {
                self.project_io_error = Some(format!("Projekt se nepodařilo uložit: {error}"));
                false
            }
        }
    }

    /// Marks the project saved only after the file is on disk.
    fn apply_saved(&mut self, project: Project, path: PathBuf) {
        self.project.camera = project.camera;
        self.project_path = Some(path);
        self.saved_document = self.snapshot();
        self.project_io_error = None;
        self.refresh_dirty();
    }

    #[cfg(test)]
    fn save_to_path(&mut self, path: &Path) -> Result<(), String> {
        let mut project = self.project.clone();
        project.camera = self.camera_settings();
        persist::write_project(path, &project)?;
        self.apply_saved(project, path.to_path_buf());
        Ok(())
    }

    /// Opens a project file. The whole file is validated before the open scene
    /// is replaced, and the active path changes only after that succeeded.
    fn open_project(&mut self, path: &Path) -> Result<(), String> {
        let project = persist::read_project(path).map_err(|error| {
            self.project_io_error = Some(error.clone());
            error
        })?;
        let camera = project.camera.clone();
        self.try_set_project(project)?;
        self.restore_camera(&camera);
        self.project_path = Some(path.to_path_buf());
        self.saved_document = self.snapshot();
        self.project_io_error = None;
        self.refresh_dirty();
        Ok(())
    }

    fn handle_history_shortcuts(&mut self, ctx: &egui::Context) {
        // A focused text field keeps its own text undo, as usual.
        if ctx.wants_keyboard_input() {
            return;
        }
        let (undo, redo) = ctx.input(|input| {
            let command = input.modifiers.command;
            (
                command && !input.modifiers.shift && input.key_pressed(egui::Key::Z),
                command
                    && ((input.modifiers.shift && input.key_pressed(egui::Key::Z))
                        || input.key_pressed(egui::Key::Y)),
            )
        });
        if undo {
            self.undo();
        } else if redo {
            self.redo();
        }
    }

    /// Runs an action immediately when nothing would be lost, otherwise asks
    /// what to do with the unsaved work first.
    fn request_action(&mut self, action: PendingAction) {
        if self.has_unsaved_work() {
            self.pending_action_error = None;
            self.pending_action = Some(action);
        } else {
            self.perform_action(action);
        }
    }

    fn perform_action(&mut self, action: PendingAction) {
        match action {
            PendingAction::NewProject => {
                self.project_path = None;
                self.set_project(Project::empty());
            }
            PendingAction::OpenProject => {
                if let Some(path) = self.choose_open_path() {
                    if let Err(error) = self.open_project(&path) {
                        self.project_io_error = Some(error);
                    }
                }
            }
            PendingAction::LoadSample(project) => {
                self.project_path = None;
                self.set_project(project);
            }
            PendingAction::Quit => self.exit_requested = true,
        }
    }

    fn finish_action(&mut self) {
        let Some(action) = self.pending_action.take() else {
            return;
        };
        self.pending_action_error = None;
        self.perform_action(action);
    }

    fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending_action.clone() else {
            return;
        };
        egui::Window::new("Neuložené změny")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(format!(
                    "{} může zahodit neuloženou práci. Co s ní?",
                    action.label()
                ));
                ui.label(
                    egui::RichText::new(
                        "Neuložený návrh materiálu ani rozpracovaný průlet se do souboru samy neukládají.",
                    )
                    .small(),
                );
                ui.add_space(6.0);
                if let Some(error) = &self.pending_action_error {
                    ui.label(egui::RichText::new(error).color(egui::Color32::DARK_RED));
                }
                ui.horizontal(|ui| {
                    if ui.button("Uložit").clicked() {
                        if self.save_project(false) {
                            self.finish_action();
                        } else {
                            self.pending_action_error = Some(
                                "Uložení nedoběhlo, akce zatím neproběhla. Zkuste to znovu nebo zvolte Zahodit."
                                    .to_string(),
                            );
                        }
                    }
                    if ui.button("Zahodit").clicked() {
                        self.finish_action();
                    }
                    if ui.button("Zrušit").clicked() {
                        self.pending_action = None;
                        self.pending_action_error = None;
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
                        self.effects_panel(ui);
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
                self.material_controls(ui);
                let names = self
                    .project
                    .materials
                    .iter()
                    .map(|rule| rule.name.clone())
                    .collect::<Vec<_>>();
                for name in names {
                    self.material_rule_ui(ui, &name);
                }
            });
    }

    fn effects_panel(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("Efekty")
            .default_open(true)
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(
                        "Vyberte průlety (Ctrl+kliknutím přidáte další) a složte z nich znovupoužitelný efekt.",
                    )
                    .small(),
                );
                let selected = self
                    .selected_flights
                    .iter()
                    .filter_map(|key| {
                        self.timeline
                            .flight_by_key(key)
                            .map(|flight| flight.name.clone())
                    })
                    .collect::<Vec<_>>();
                ui.label(format!(
                    "Vybrané průlety: {}",
                    if selected.is_empty() {
                        "žádný".to_string()
                    } else {
                        selected.join(", ")
                    }
                ));
                ui.horizontal(|ui| {
                    ui.label("Název");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.effect_name).desired_width(110.0),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Počátek");
                    for (index, label) in ["X", "Y", "Z"].iter().enumerate() {
                        ui.label(*label);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.effect_origin[index])
                                .desired_width(52.0),
                        );
                    }
                });
                if ui.button("Vytvořit efekt z výběru").clicked() {
                    self.create_effect_from_selection();
                }
                if let Some(error) = &self.effect_error {
                    ui.label(egui::RichText::new(error).color(egui::Color32::RED));
                }

                let effect_rows: Vec<(String, Vec<String>)> = {
                    let statements = &self.editor_model.program().statements;
                    self.editor_model
                        .effect_names()
                        .into_iter()
                        .map(|name| {
                            let flights = effect::effect_flights(statements, &name);
                            (name, flights)
                        })
                        .collect()
                };
                let placements = effect::placements(&self.editor_model.program().statements);
                let mut pending: Option<(Vec<usize>, Command, EditOrigin)> = None;
                let mut removed: Option<Vec<usize>> = None;
                for (effect_name, effect_flights) in &effect_rows {
                    let own = placements
                        .iter()
                        .filter(|placement| &placement.effect == effect_name)
                        .cloned()
                        .collect::<Vec<_>>();
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(effect_name).strong().color(BURGUNDY),
                        );
                        ui.label(format!("{} umístění", own.len()));
                        if ui.button("Vložit umístění").clicked() {
                            self.insert_effect_placement(effect_name);
                        }
                    });
                    ui.label(
                        egui::RichText::new(format!(
                            "průlety: {}",
                            if effect_flights.is_empty() {
                                "—".to_string()
                            } else {
                                effect_flights.join(", ")
                            }
                        ))
                        .small(),
                    );
                    for placement in &own {
                        let mut start = placement.start;
                        let mut position = placement.position;
                        let mut rotation = placement.rotation;
                        let field_key = format!("{:?}", placement.path);
                        let mut changed = false;
                        ui.horizontal(|ui| {
                            ui.label(format!("Umístění {}", placement.index + 1));
                            ui.label("začátek");
                            changed |= self.number_field(
                                ui,
                                format!("{field_key}:start"),
                                &mut start,
                            );
                            if ui.small_button("Odebrat").clicked() {
                                removed = Some(placement.path.clone());
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("pozice");
                            for (index, label) in ["X", "Y", "Z"].iter().enumerate() {
                                ui.label(*label);
                                changed |= self.number_field(
                                    ui,
                                    format!("{field_key}:pos{index}"),
                                    &mut position[index],
                                );
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("otočení Z (°)");
                            changed |= self.number_field(
                                ui,
                                format!("{field_key}:rotation"),
                                &mut rotation,
                            );
                        });
                        if changed {
                            pending = Some((
                                placement.path.clone(),
                                Command::Place {
                                    effect: effect_name.clone(),
                                    start: start.max(0.0),
                                    position,
                                    rotation,
                                },
                                EditOrigin::Placement(field_key.clone()),
                            ));
                        }
                    }
                }
                if let Some(path) = removed {
                    self.remove_effect_placement(&path);
                } else if let Some((path, command, origin)) = pending {
                    match self.try_edit_tile_command(&path, command, origin) {
                        Ok(()) => self.sync_timeline_view(),
                        Err(message) => self.effect_error = Some(message),
                    }
                }
            });
    }

    fn material_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("Nový materiál").clicked() {
                self.material_new_open = true;
                self.material_new_error = None;
                self.material_new_name = material::unique_material_name(
                    self.project.materials.iter().map(|rule| rule.name.as_str()),
                    "novy_material",
                );
            }
            if ui.button("Ukázka: chladnouci_jiskra").clicked() {
                self.add_material_rule(material::cooling_spark_rule());
            }
        });
        if self.material_new_open {
            ui.horizontal(|ui| {
                ui.label("Název nového materiálu");
                ui.add(
                    egui::TextEdit::singleline(&mut self.material_new_name).desired_width(140.0),
                );
                if ui.button("Vytvořit").clicked() {
                    self.create_material();
                }
                if ui.button("Zrušit").clicked() {
                    self.material_new_open = false;
                    self.material_new_error = None;
                }
            });
        }
        if let Some(error) = &self.material_new_error {
            ui.label(egui::RichText::new(error).color(egui::Color32::RED));
        }
    }

    /// Creates the material whose name is typed in the panel. Creating a
    /// material only adds it to the project: no command starts using it, so the
    /// scene keeps its colours.
    fn create_material(&mut self) {
        let name = self.material_new_name.trim().to_string();
        if let Err(message) = material::validate_material_name(&name) {
            self.material_new_error = Some(message);
            return;
        }
        if self.project.materials.iter().any(|rule| rule.name == name) {
            self.material_new_error = Some(format!("Materiál s názvem `{name}` už existuje."));
            return;
        }
        let rule = MaterialRule {
            name,
            source: material::NEW_MATERIAL_SOURCE.to_string(),
        };
        if self.add_material_rule(rule) {
            self.material_new_open = false;
            self.material_new_error = None;
        }
    }

    fn copy_material(&mut self, from: &str) {
        let Some(source) = self.committed_material(from).map(str::to_string) else {
            return;
        };
        let name = material::unique_material_name(
            self.project.materials.iter().map(|rule| rule.name.as_str()),
            &format!("{from}_kopie"),
        );
        self.add_material_rule(MaterialRule { name, source });
    }

    /// Adds a complete material rule and compiles it into the registry. It is
    /// one history step, and the caller decides whether to report failure.
    fn add_material_rule(&mut self, mut rule: MaterialRule) -> bool {
        rule.name = material::unique_material_name(
            self.project
                .materials
                .iter()
                .map(|existing| existing.name.as_str()),
            &rule.name,
        );
        if let Err(diagnostics) = self.material_registry.update(&rule.name, &rule.source) {
            self.material_new_error = Some(format!(
                "Materiál nejde přeložit: {}",
                diagnostics
                    .into_iter()
                    .map(|diagnostic| diagnostic.message)
                    .collect::<Vec<_>>()
                    .join("\n")
            ));
            return false;
        }
        self.material_drafts
            .insert(rule.name.clone(), rule.source.clone());
        self.project.materials.push(rule);
        self.record_edit(EditOrigin::Other);
        true
    }

    fn material_rule_ui(&mut self, ui: &mut egui::Ui, name: &str) {
        let committed = self
            .committed_material(name)
            .unwrap_or_default()
            .to_string();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(name).strong().color(BURGUNDY));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Vytvořit kopii").clicked() {
                    self.copy_material(name);
                }
            });
        });
        let mut edited = self
            .material_drafts
            .get(name)
            .cloned()
            .unwrap_or_else(|| committed.clone());
        let response = ui.add(
            egui::TextEdit::multiline(&mut edited)
                .id_source(("material_rule", name))
                .font(egui::TextStyle::Monospace)
                .desired_rows(4),
        );
        if response.changed() {
            // A draft never replaces the confirmed rule; it is only stored and
            // validated so the diagnostics are visible while typing.
            self.material_drafts
                .insert(name.to_string(), edited.clone());
            match material::compile_rule(&edited) {
                Ok(_) => {
                    self.material_errors.remove(name);
                }
                Err(diagnostics) => {
                    self.material_errors.insert(name.to_string(), diagnostics);
                }
            }
        }
        let pending = edited != committed;
        if pending {
            ui.horizontal(|ui| {
                if ui.button("Použít").clicked() {
                    self.commit_material(name);
                }
                if ui.button("Vrátit").clicked() {
                    self.material_drafts
                        .insert(name.to_string(), committed.clone());
                    self.material_errors.remove(name);
                }
                ui.label(
                    egui::RichText::new("Neuložený návrh")
                        .small()
                        .color(BURGUNDY),
                );
            });
        }
        if response.lost_focus() && pending {
            self.commit_material(name);
        }
        if let Some(diagnostics) = self.material_errors.get(name) {
            for diagnostic in diagnostics {
                ui.label(
                    egui::RichText::new(format!("Materiál nejde přeložit: {}", diagnostic.message))
                        .color(egui::Color32::RED),
                );
            }
            ui.label(
                egui::RichText::new("Projekt zatím používá poslední funkční pravidlo.").small(),
            );
        }
    }

    /// Applies the material draft. An invalid rule keeps the last working one,
    /// leaves the project and the saved state untouched and reports why.
    fn commit_material(&mut self, name: &str) -> bool {
        let Some(draft) = self.material_drafts.get(name).cloned() else {
            return false;
        };
        if self.committed_material(name) == Some(draft.as_str()) {
            self.material_errors.remove(name);
            return true;
        }
        match self.material_registry.update(name, &draft) {
            Ok(()) => {
                if let Some(rule) = self
                    .project
                    .materials
                    .iter_mut()
                    .find(|rule| rule.name == name)
                {
                    rule.source = draft;
                }
                self.material_errors.remove(name);
                self.record_edit(EditOrigin::Material(name.to_string()));
                true
            }
            Err(diagnostics) => {
                self.material_errors.insert(name.to_string(), diagnostics);
                false
            }
        }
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
                let mut visibility_changed = false;
                for layer in &mut self.project.layer_visibility {
                    if ui.checkbox(&mut layer.visible, &layer.name).changed() {
                        visibility_changed = true;
                    }
                }
                if visibility_changed {
                    self.refresh_dirty();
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
            Command::Flight {
                name,
                start,
                layer,
                body,
            } => {
                ui.label(egui::RichText::new("Průlet").strong().color(BURGUNDY));
                ui.label(format!("Název: {name} · {} kroků", body.len()));
                ui.horizontal(|ui| {
                    ui.label("Začátek (s)");
                    changed |= self.number_field(ui, format!("{key}:flight_start"), start);
                });
                if *start < 0.0 {
                    *start = 0.0;
                }
                ui.horizontal(|ui| {
                    ui.label("Vrstva");
                    if let Some(new_layer) =
                        self.name_field(ui, format!("{key}:flight_layer"), layer.as_str())
                    {
                        *layer = new_layer;
                    }
                });
                ui.label(
                    "Posun začátku přenáší jen tento průlet. Jeho dráha i ostatní průlety zůstanou.",
                );
            }
            Command::Pose {
                x,
                y,
                z,
                heading,
                right,
            } => {
                ui.label(
                    egui::RichText::new("Počáteční póza")
                        .strong()
                        .color(BURGUNDY),
                );
                ui.horizontal(|ui| {
                    ui.label("X");
                    changed |= self.number_field(ui, format!("{key}:pose_x"), x);
                    ui.label("Y");
                    changed |= self.number_field(ui, format!("{key}:pose_y"), y);
                    ui.label("Z");
                    changed |= self.number_field(ui, format!("{key}:pose_z"), z);
                });
                ui.horizontal(|ui| {
                    ui.label("HEADING");
                    for (index, label) in ["X", "Y", "Z"].iter().enumerate() {
                        ui.label(*label);
                        changed |= self.number_field(
                            ui,
                            format!("{key}:heading{index}"),
                            &mut heading[index],
                        );
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("RIGHT");
                    for (index, label) in ["X", "Y", "Z"].iter().enumerate() {
                        ui.label(*label);
                        changed |=
                            self.number_field(ui, format!("{key}:right{index}"), &mut right[index]);
                    }
                });
                ui.label("Osy musí být nenulové a nesmí být rovnoběžné.");
            }
            Command::Effect { name, body } => {
                ui.label(egui::RichText::new("Efekt").strong().color(BURGUNDY));
                ui.label(format!(
                    "`{name}` obsahuje {} průletů. Upravte je v programu; změna platí pro všechna umístění.",
                    body.len()
                ));
                ui.label(
                    egui::RichText::new(
                        "Umístění (začátek, pozici a otočení) upravíte v panelu Efekty.",
                    )
                    .small(),
                );
            }
            Command::Place {
                effect,
                start,
                position,
                rotation,
            } => {
                ui.label(
                    egui::RichText::new("Umístění efektu")
                        .strong()
                        .color(BURGUNDY),
                );
                ui.label(format!("Efekt `{effect}`"));
                ui.horizontal(|ui| {
                    ui.label("Začátek (s)");
                    changed |= self.number_field(ui, format!("{key}:place_start"), start);
                });
                ui.horizontal(|ui| {
                    ui.label("Počátek");
                    for (index, label) in ["X", "Y", "Z"].iter().enumerate() {
                        ui.label(*label);
                        changed |= self.number_field(
                            ui,
                            format!("{key}:place_pos{index}"),
                            &mut position[index],
                        );
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Otočení (°)");
                    changed |= self.number_field(ui, format!("{key}:place_rotation"), rotation);
                });
                ui.label(
                    egui::RichText::new(
                        "Otočení je kolem světové osy Z kolem počátku umístění. Rychlost ani měřítko se nemění.",
                    )
                    .small(),
                );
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
        let flight_rows = self.timeline.flights().len().min(6) as f32;
        egui::TopBottomPanel::bottom("timeline")
            .exact_height(158.0 + flight_rows * 18.0)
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
                self.sync_timeline_view();
                let mut scene_time = self.scene_time;
                let timeline_end = self.timeline.scene_end();
                let view_end = self.timeline_view_end;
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
                let timeline_x = |time: f32| timeline_ruler_x(ruler_rect, time, view_end);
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
                    format!("{} s", text::decimal(view_end)),
                    egui::FontId::proportional(10.0),
                    egui::Color32::DARK_GRAY,
                );
                // The end of the content is marked separately from the end of
                // the ruler: the space behind it is where a flight can go.
                if view_end > timeline_end + 1e-4 {
                    let end_x = timeline_x(timeline_end);
                    ruler_painter.line_segment(
                        [
                            egui::pos2(end_x, ruler_rect.top() + 10.0),
                            egui::pos2(end_x, ruler_rect.bottom()),
                        ],
                        egui::Stroke::new(1.0_f32, egui::Color32::from_gray(150)),
                    );
                    ruler_painter.text(
                        egui::pos2(end_x + 3.0, ruler_rect.top()),
                        egui::Align2::LEFT_TOP,
                        format!("konec {} s", text::decimal(timeline_end)),
                        egui::FontId::proportional(9.0),
                        egui::Color32::from_gray(120),
                    );
                }
                let playhead_rect = egui::Rect::from_center_size(
                    egui::pos2(timeline_x(self.scene_time), ruler_rect.center().y),
                    egui::vec2(14.0, ruler_rect.height()),
                );
                let playhead_response = ui.interact(
                    playhead_rect,
                    egui::Id::new("timeline_playhead"),
                    egui::Sense::drag(),
                );
                // A flight drag owns the pointer; it never moves the playhead.
                if playhead_response.dragged() && self.flight_drag.is_none() {
                    if let Some(position) = playhead_response.interact_pointer_pos() {
                        self.scene_time =
                            timeline_ruler_time(ruler_rect, position.x, view_end).min(timeline_end);
                        self.playing = false;
                        self.follow_end = false;
                    }
                }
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
                ruler_painter.add(egui::Shape::convex_polygon(
                    vec![
                        egui::pos2(playhead_x - 5.0, ruler_rect.top()),
                        egui::pos2(playhead_x + 5.0, ruler_rect.top()),
                        egui::pos2(playhead_x, ruler_rect.top() + 7.0),
                    ],
                    BURGUNDY,
                    egui::Stroke::NONE,
                ));
                playhead_response
                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                    .on_hover_text("Táhněte playhead myší pro posun času scény.");

                let flights: Vec<(String, String, f32, f32)> = self
                    .timeline
                    .flights()
                    .iter()
                    .map(|flight| {
                        let label = match &flight.placement {
                            Some(placement) => format!(
                                "{} · {} #{}",
                                flight.name,
                                placement.effect,
                                placement.index + 1
                            ),
                            None => flight.name.clone(),
                        };
                        (flight.key.clone(), label, flight.start, flight.end)
                    })
                    .collect();
                for (index, (key, label, start, end)) in flights.iter().enumerate() {
                    let (row_rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 18.0),
                        egui::Sense::hover(),
                    );
                    let hit = ui.interact(
                        row_rect,
                        egui::Id::new(("flight_row", index)),
                        egui::Sense::click_and_drag(),
                    );
                    if hit.drag_started() {
                        if let Some(position) = hit.interact_pointer_pos() {
                            self.begin_flight_drag(
                                key,
                                *start,
                                timeline_ruler_x(ruler_rect, *start, view_end),
                                position.x,
                            );
                        }
                    }
                    if hit.dragged() {
                        if let Some(position) = hit.interact_pointer_pos() {
                            self.drag_flight_to(ruler_rect, position.x);
                        }
                    }
                    if hit.drag_stopped() {
                        if let Err(message) = self.finish_flight_drag() {
                            self.tile_action_error = Some(message);
                        }
                    }
                    if hit.clicked() {
                        let additive = ctx
                            .input(|input| input.modifiers.command || input.modifiers.shift);
                        self.toggle_flight_selection(key, additive);
                    }
                    let drag = self
                        .flight_drag
                        .as_ref()
                        .filter(|drag| &drag.key == key)
                        .cloned();
                    let shown_start = drag
                        .as_ref()
                        .map_or(*start, |drag| drag.proposed_start);
                    let selected = self.selected_flights.contains(key);
                    let painter = ui.painter_at(row_rect);
                    painter.text(
                        egui::pos2(row_rect.left(), row_rect.top()),
                        egui::Align2::LEFT_TOP,
                        format!("Průlet · {label}"),
                        egui::FontId::proportional(9.0),
                        BURGUNDY,
                    );
                    let left = timeline_ruler_x(ruler_rect, shown_start, self.timeline_view_end);
                    let duration = (*end - *start).max(0.0);
                    let right = timeline_ruler_x(
                        ruler_rect,
                        shown_start + duration,
                        self.timeline_view_end,
                    )
                    .max(left + 6.0);
                    let bar_rect = egui::Rect::from_min_max(
                        egui::pos2(left, row_rect.top() + 9.0),
                        egui::pos2(right, row_rect.bottom() - 1.0),
                    );
                    painter.rect_filled(
                        bar_rect,
                        2.0,
                        if selected || drag.is_some() {
                            BURGUNDY
                        } else {
                            SKY_BLUE
                        },
                    );
                    painter.rect_stroke(
                        bar_rect,
                        2.0,
                        egui::Stroke::new(1.0_f32, BURGUNDY),
                    );
                    painter.text(
                        egui::pos2(left + 3.0, row_rect.top() + 8.0),
                        egui::Align2::LEFT_BOTTOM,
                        match &drag {
                            Some(drag) => format!(
                                "{} → {} s",
                                text::seconds(drag.origin_start),
                                text::seconds(drag.proposed_start)
                            ),
                            None => format!(
                                "{} – {} s",
                                text::seconds(*start),
                                text::seconds(*end)
                            ),
                        },
                        egui::FontId::proportional(8.0),
                        if drag.is_some() {
                            egui::Color32::WHITE
                        } else {
                            egui::Color32::DARK_GRAY
                        },
                    );
                    hit.on_hover_text(
                        "Kliknutím vyberete průlet, Ctrl+kliknutím přidáte další do výběru pro efekt. Tažením posunete začátek, Esc tažení zruší.",
                    );
                }
                if self.flight_drag.is_some()
                    && ctx.input(|input| input.key_pressed(egui::Key::Escape))
                {
                    self.cancel_flight_drag();
                }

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
                    // Left mouse free-looks; it never turns the Wisp.
                    let primary_down =
                        ctx.input(|input| input.pointer.button_down(egui::PointerButton::Primary));
                    let primary_pressed = ctx
                        .input(|input| input.pointer.button_pressed(egui::PointerButton::Primary));
                    if primary_pressed && response.hovered() && self.author_dialog.is_none() {
                        self.start_looking();
                    }
                    if self.looking {
                        if primary_down {
                            let delta = ctx.input(|input| input.pointer.delta());
                            self.look_by(glam::Vec2::new(delta.x, delta.y));
                        } else {
                            self.stop_looking();
                        }
                    }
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

    /// Layer, start time and start position of the prepared flight, plus the
    /// recording controls. Only the layer is chosen here; the time comes from
    /// the playhead and the pose from the authoring Wisp.
    fn flight_overlay(&mut self, ui: &mut egui::Ui) {
        let Some((name, mut layer, start, position, recording, open_stroke)) =
            self.flight_session.as_ref().map(|session| {
                (
                    session.name.clone(),
                    session.layer.clone(),
                    session.start,
                    session.start_pose.position,
                    session.recording,
                    session.open_stroke,
                )
            })
        else {
            return;
        };
        ui.label(
            egui::RichText::new(format!("Průlet · {name}"))
                .strong()
                .color(BURGUNDY),
        );
        ui.horizontal(|ui| {
            ui.label("Vrstva");
            ui.add(egui::TextEdit::singleline(&mut layer).desired_width(96.0));
            let layers = self.editor_model.target_names(TargetKind::Layer);
            if !layers.is_empty() {
                egui::ComboBox::from_id_source("flight_layer_pick")
                    .selected_text("vybrat")
                    .show_ui(ui, |ui| {
                        for candidate in &layers {
                            if ui
                                .selectable_label(layer == *candidate, candidate)
                                .clicked()
                            {
                                layer = candidate.clone();
                            }
                        }
                    });
            }
        });
        let changed = self
            .flight_session
            .as_ref()
            .is_some_and(|session| session.layer != layer);
        if changed {
            if let Some(session) = &mut self.flight_session {
                session.layer = layer.clone();
            }
        }
        ui.label(
            egui::RichText::new(format!(
                "Začátek {} · místo {} · {} · {}",
                text::seconds(start),
                text::decimal(position.x),
                text::decimal(position.y),
                text::decimal(position.z)
            ))
            .small(),
        );
        if recording {
            ui.label(
                egui::RichText::new(format!(
                    "Nahrává se: {layer} · globální čas {} · tah {}",
                    text::seconds(self.scene_time),
                    if open_stroke { "zapnutý" } else { "vypnutý" }
                ))
                .strong()
                .color(BURGUNDY),
            );
        } else {
            ui.label(egui::RichText::new("Připraveno. Záznam spustí společný čas scény.").small());
        }
        let mut finish = false;
        let mut discard = false;
        ui.horizontal(|ui| {
            if recording {
                finish = ui.button("Dokončit průlet").clicked();
            } else if ui.button("Spustit záznam").clicked() {
                self.start_flight_recording();
            }
            discard = ui.button("Zahodit průlet").clicked();
        });
        if finish {
            self.finish_flight();
        }
        if discard {
            self.discard_flight();
        }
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
                        if self.flight_session.is_some() {
                            ui.separator();
                            self.flight_overlay(ui);
                        } else if ui
                            .button("Nahrát průlet od tohoto času")
                            .on_hover_text(
                                "Připraví nový průlet: playhead určí čas, současná póza místo startu.",
                            )
                            .clicked()
                        {
                            self.prepare_flight();
                        }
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
                                "W/O/L letí, pravé tlačítko + myš řídí (táhni k sobě = nahoru), levé tlačítko rozhlíží bez změny směru, Esc se vrátí."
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
        // The starting pose comes from the compiled program, not from the last
        // movement vector.
        let pose = match &self.flight_session {
            Some(session) => session.start_pose,
            None => self.timeline.end_pose(),
        };
        let time = match &self.flight_session {
            Some(session) => session.start,
            None => self.timeline.scene_end(),
        };
        self.enter_flight_at(pose, time);
        if self.flight_session.is_none() {
            self.author_status = Some("Jsem Wispa: letíte z konce programu.".to_string());
        }
    }

    fn enter_flight_at(&mut self, pose: Pose, time: f32) {
        if self.flying {
            return;
        }
        self.author_saved_camera = Some(self.camera.clone());
        self.author_saved_enabled = self.authoring_enabled;
        self.authoring_enabled = true;
        self.flying = true;
        self.playing = false;
        self.author_dialog = None;
        self.author_pose = pose;
        self.scene_time = time;
    }

    fn exit_flight(&mut self) {
        if !self.flying {
            return;
        }
        self.cancel_gesture();
        self.stop_steering();
        self.stop_looking();
        self.flying = false;
        self.authoring_enabled = self.author_saved_enabled;
        if let Some(camera) = self.author_saved_camera.take() {
            self.camera = camera;
        }
        self.author_stroke = None;
        self.flight_session = None;
        self.author_destination = Destination::End;
        self.held_translation = None;
        self.author_status = Some("Zpět v editoru.".to_string());
        self.scene_time = self.scene_time.min(self.timeline.scene_end());
    }

    /// Losing focus drops an unfinished gesture before the mouse capture is
    /// released, so the release can never confirm a half-made turn. The pose
    /// returns to the start of that gesture.
    fn handle_focus_lost(&mut self) {
        self.author_keys_down.clear();
        self.held_translation = None;
        self.raw_mouse = glam::Vec2::ZERO;
        if self.author_gesture.is_some() {
            self.cancel_gesture();
        }
        self.stop_steering();
        self.stop_looking();
    }

    /// True while a timed flight records and no dialog is open: the keyboard
    /// then belongs to the flight, so W flies instead of typing into a field.
    /// An open dialog always gets the keyboard back, because it must accept a
    /// name or a number.
    fn flight_owns_keyboard(&self) -> bool {
        self.author_dialog.is_none()
            && self
                .flight_session
                .as_ref()
                .is_some_and(|session| session.recording)
    }

    /// Real time spent waiting during a flight is part of the performance, so
    /// it is written as a `WAIT` before the next command.
    fn advance_flight_session(&mut self, dt: f32) {
        if !self.flight_owns_keyboard() || self.author_gesture.is_some() {
            return;
        }
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        if let Some(session) = &mut self.flight_session {
            session.idle += dt;
        }
    }

    fn flush_flight_idle(&mut self) {
        if let Some(session) = &mut self.flight_session {
            if session.recording && session.idle > 1e-4 {
                session.commands.push(Command::Wait {
                    seconds: session.idle,
                });
                session.idle = 0.0;
            }
        }
    }

    fn pose_command(pose: Pose) -> Command {
        Command::Pose {
            x: pose.position.x,
            y: pose.position.y,
            z: pose.position.z,
            heading: [pose.heading.x, pose.heading.y, pose.heading.z],
            right: [pose.right.x, pose.right.y, pose.right.z],
        }
    }

    /// The document plus the unfinished flight, used only for the live view.
    fn flight_preview(&self, pending: &[Command]) -> Option<Timeline> {
        let session = self.flight_session.as_ref()?;
        let mut body = vec![Self::pose_command(session.start_pose)];
        body.extend(session.commands.iter().cloned());
        // Real time that is still waiting keeps the preview at the shared
        // clock, so the original scene keeps playing while the author waits.
        if session.recording && session.idle > 1e-5 {
            body.push(Command::Wait {
                seconds: session.idle,
            });
        }
        body.extend_from_slice(pending);
        if session.open_stroke {
            body.push(Command::EndStroke);
        }
        let flight = Command::Flight {
            name: session.name.clone(),
            start: session.start,
            layer: session.layer.clone(),
            body: authoring::statements(body),
        };
        let mut editor = self.editor_model.clone();
        editor.append(flight).ok()?;
        compile_source(editor.source()).ok()
    }

    /// Prepares a flight at the current playhead time and the current authoring
    /// pose. Only the start button starts the shared clock.
    /// Grows the visible range so the content always has room behind it. It
    /// never shrinks, so a flight bar cannot jump while an author works.
    fn sync_timeline_view(&mut self) {
        let needed = default_view_end(self.timeline.scene_end());
        if !self.timeline_view_end.is_finite() || self.timeline_view_end < needed {
            self.timeline_view_end = needed;
        }
    }

    /// Tile path of a flight row. A flight instanced by an effect resolves to
    /// the definition card, because editing it changes every placement.
    fn flight_tile_path(&self, key: &str) -> Option<Vec<usize>> {
        let flight = self.timeline.flight_by_key(key);
        let effect = flight
            .and_then(|flight| flight.placement.as_ref())
            .map(|placement| placement.effect.as_str());
        let flight_name = flight.map_or(key, |flight| flight.name.as_str());
        let statements = &self.editor_model.program().statements;
        let Some(effect) = effect else {
            return statements.iter().enumerate().find_map(|(index, statement)| {
                matches!(&statement.command, Command::Flight { name, .. } if name == flight_name)
                    .then_some(vec![index])
            });
        };
        let (effect_path, body) =
            statements
                .iter()
                .enumerate()
                .find_map(|(index, statement)| match &statement.command {
                    Command::Effect { name, body } if name == effect => Some((index, body)),
                    _ => None,
                })?;
        let flight_index = body.iter().position(|statement| {
            matches!(&statement.command, Command::Flight { name, .. } if name == flight_name)
        })?;
        Some(vec![effect_path, flight_index])
    }

    /// Opens one flight's card and its properties without touching the
    /// multi-selection. Selection alone changes no time, camera or document.
    fn open_flight_tile(&mut self, key: &str) {
        let Some(path) = self.flight_tile_path(key) else {
            return;
        };
        if self.selected_tile.as_ref() == Some(&path) {
            return;
        }
        self.selected_tile = Some(path);
        self.number_buffers.clear();
        self.name_buffers.clear();
    }

    fn select_flight(&mut self, key: &str) {
        self.selected_flights = vec![key.to_string()];
        self.open_flight_tile(key);
        self.sync_effect_origin_default();
    }

    /// Click picks one flight, Ctrl/Shift+click adds or removes one. The
    /// multi-selection is what `Vytvořit efekt z výběru` works on.
    fn toggle_flight_selection(&mut self, key: &str, additive: bool) {
        if !additive {
            self.select_flight(key);
            return;
        }
        match self
            .selected_flights
            .iter()
            .position(|existing| existing == key)
        {
            Some(index) => {
                self.selected_flights.remove(index);
            }
            None => self.selected_flights.push(key.to_string()),
        }
        self.open_flight_tile(key);
        self.sync_effect_origin_default();
    }

    /// The effect origin starts at the pose of the first selected flight, which
    /// is what keeps the original assembly where it was.
    fn sync_effect_origin_default(&mut self) {
        let Some(key) = self.selected_flights.first() else {
            return;
        };
        let Some(flight) = self.timeline.flight_by_key(key) else {
            return;
        };
        let position = flight.pose_at(flight.start).position;
        self.effect_origin = [
            text::editable(position.x),
            text::editable(position.y),
            text::editable(position.z),
        ];
    }

    /// The one operation behind both the inspector's start field and the
    /// timeline drag: it moves this flight's start and keeps its pose and the
    /// shape of its path. A rejected move leaves the scene untouched.
    fn set_flight_start(&mut self, key: &str, start: f32) -> Result<(), String> {
        if !start.is_finite() {
            return Err("Začátek průletu musí být konečné číslo.".to_string());
        }
        let start = start.max(0.0);
        // A flight inside an effect cannot move on its own: its placement moves
        // as a whole, so the internal timing of the effect stays intact.
        if let Some(info) = self.timeline.flight_by_key(key).cloned() {
            if let Some(placement) = info.placement {
                self.shift_placement(&placement.effect, placement.index, start - info.start)?;
                self.sync_timeline_view();
                return Ok(());
            }
        }
        let Some(path) = self.flight_tile_path(key) else {
            return Err(format!("Průlet `{key}` v programu není."));
        };
        let Some(tile) = self
            .editor_model
            .tiles()
            .into_iter()
            .find(|tile| tile.path == path)
        else {
            return Err(format!("Průlet `{key}` v programu není."));
        };
        let Command::Flight {
            name: flight_name,
            layer,
            body,
            ..
        } = tile.command.clone()
        else {
            return Err(format!("Karta `{key}` není průlet."));
        };
        self.try_edit_tile_command(
            &path,
            Command::Flight {
                name: flight_name,
                start,
                layer,
                body,
            },
            EditOrigin::Flight,
        )?;
        self.select_flight(key);
        Ok(())
    }

    /// Moves one placement's start by `delta` and leaves its position, its
    /// rotation and every other placement untouched.
    fn shift_placement(&mut self, effect: &str, index: usize, delta: f32) -> Result<(), String> {
        let Some(placement) = effect::placements(&self.editor_model.program().statements)
            .into_iter()
            .find(|placement| placement.effect == effect && placement.index == index)
        else {
            return Err(format!("Umístění efektu `{effect}` v programu není."));
        };
        self.try_edit_tile_command(
            &placement.path,
            Command::Place {
                effect: effect.to_string(),
                start: (placement.start + delta).max(0.0),
                position: placement.position,
                rotation: placement.rotation,
            },
            EditOrigin::Other,
        )?;
        Ok(())
    }

    /// Replaces the whole program source after validating it. The open scene is
    /// untouched when the new source does not compile.
    fn replace_source(&mut self, source: String, origin: EditOrigin) -> Result<(), String> {
        let mut editor = self.editor_model.clone();
        editor.update_source(&source).map_err(|diagnostics| {
            diagnostics
                .into_iter()
                .map(|diagnostic| diagnostic.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        })?;
        self.commit_editor_model_with(editor, None, origin)
    }

    fn create_effect_from_selection(&mut self) {
        self.effect_error = None;
        if self.selected_flights.is_empty() {
            self.effect_error = Some(
                "Vyberte průlety: klikněte na řádek průletu, Ctrl+kliknutím přidáte další."
                    .to_string(),
            );
            return;
        }
        if let Some((label, effect_name)) = self
            .selected_flights
            .iter()
            .filter_map(|key| self.timeline.flight_by_key(key))
            .find_map(|flight| {
                flight
                    .placement
                    .as_ref()
                    .map(|placement| (flight.name.as_str(), placement.effect.as_str()))
            })
        {
            self.effect_error = Some(format!(
                "Průlet `{label}` už je uvnitř efektu {effect_name}. Efekty se v této verzi nevnořují."
            ));
            return;
        }
        let origin = match (
            text::parse_number(&self.effect_origin[0]),
            text::parse_number(&self.effect_origin[1]),
            text::parse_number(&self.effect_origin[2]),
        ) {
            (Some(x), Some(y), Some(z)) => glam::Vec3::new(x, y, z),
            _ => {
                self.effect_error = Some("Počátek efektu musí být tři čísla X, Y a Z.".to_string());
                return;
            }
        };
        let name = self.effect_name.trim().to_string();
        let flights = self
            .selected_flights
            .iter()
            .filter_map(|key| self.timeline.flight_by_key(key).map(|f| f.name.clone()))
            .collect::<Vec<_>>();
        let result = effect::create_effect(&self.project.source, &flights, &name, origin);
        if self.apply_effect_change(result).is_ok() {
            self.selected_flights.clear();
            self.selected_tile = None;
            self.effect_name = effect::unique_effect_name(
                self.editor_model.effect_names().iter().map(String::as_str),
                "efekt",
            );
            self.author_status = Some(format!("Efekt {name} vytvořen."));
        }
    }

    /// Applies a program source produced by the effect helpers. A refused change
    /// leaves the scene untouched and only fills `effect_error`.
    fn apply_effect_change(&mut self, result: Result<String, String>) -> Result<(), String> {
        self.effect_error = None;
        match result.and_then(|source| self.replace_source(source, EditOrigin::Other)) {
            Ok(()) => {
                self.sync_timeline_view();
                Ok(())
            }
            Err(message) => {
                self.effect_error = Some(message.clone());
                Err(message)
            }
        }
    }

    /// Adds another placement of an existing effect after the current scene.
    fn insert_effect_placement(&mut self, effect_name: &str) {
        let start = self.timeline.scene_end() + 0.5;
        let position = effect::placements(&self.editor_model.program().statements)
            .into_iter()
            .find(|placement| placement.effect == effect_name)
            .map(|placement| glam::Vec3::from_array(placement.position))
            .unwrap_or(glam::Vec3::ZERO);
        let result =
            effect::insert_placement(&self.project.source, effect_name, start, position, 0.0);
        if self.apply_effect_change(result).is_ok() {
            self.author_status = Some(format!("Umístění efektu {effect_name} vloženo."));
        }
    }

    fn remove_effect_placement(&mut self, path: &[usize]) {
        let result = effect::remove_placement(&self.project.source, path);
        let _ = self.apply_effect_change(result);
    }

    /// Starts dragging a flight bar. `left_x` and `pointer_x` are ruler pixels,
    /// so the grabbed point stays exactly under the cursor.
    fn begin_flight_drag(&mut self, key: &str, origin_start: f32, left_x: f32, pointer_x: f32) {
        self.flight_drag = Some(FlightDrag {
            key: key.to_string(),
            origin_start,
            proposed_start: origin_start,
            grab_offset: pointer_x - left_x,
        });
        self.selected_flights = vec![key.to_string()];
        self.playing = false;
        self.follow_end = false;
    }

    /// One frame of a drag. Near the right edge the visible range grows instead
    /// of stopping the bar, and the same linear map keeps the bar under the
    /// pointer while it does. Nothing is written until the release.
    fn drag_flight_to(&mut self, ruler: egui::Rect, pointer_x: f32) {
        if self.flight_drag.is_none() || ruler.width() <= 0.0 {
            return;
        }
        if pointer_x >= ruler.right() - 12.0 {
            let overflow = ((pointer_x + 12.0 - ruler.right()) / ruler.width()).max(0.0);
            let step = (0.05 + overflow).min(0.25);
            self.timeline_view_end = (self.timeline_view_end * (1.0 + step)).min(3600.0);
        }
        let Some(drag) = self.flight_drag.clone() else {
            return;
        };
        let proposed =
            timeline_drag_time(ruler, pointer_x - drag.grab_offset, self.timeline_view_end);
        self.flight_drag = Some(FlightDrag {
            proposed_start: proposed,
            ..drag
        });
    }

    /// Confirms the drag. The move is one history step; a refused move leaves
    /// the document untouched and reports the reason.
    fn finish_flight_drag(&mut self) -> Result<(), String> {
        let Some(drag) = self.flight_drag.take() else {
            return Ok(());
        };
        if (drag.proposed_start - drag.origin_start).abs() <= 1e-4 {
            return Ok(());
        }
        self.set_flight_start(&drag.key, drag.proposed_start)?;
        self.sync_timeline_view();
        Ok(())
    }

    /// Escape drops the proposal: no document, no playhead, no history change.
    fn cancel_flight_drag(&mut self) {
        self.flight_drag = None;
    }

    fn prepare_flight(&mut self) {
        if self.flight_session.is_some() {
            return;
        }
        let start = if self.scene_time.is_finite() {
            self.scene_time.max(0.0)
        } else {
            0.0
        };
        let pose = self.author_pose;
        let name = self.editor_model.unique_flight_name("flight");
        let layers = self.editor_model.target_names(TargetKind::Layer);
        let layer = if self.flight_layer.is_empty() {
            layers
                .first()
                .cloned()
                .unwrap_or_else(|| "default".to_string())
        } else {
            self.flight_layer.clone()
        };
        self.flight_layer = layer.clone();
        self.flight_session = Some(FlightSession {
            name,
            layer,
            start,
            start_pose: pose,
            pose,
            idle: 0.0,
            recording: false,
            open_stroke: false,
            entered_flight: !self.flying,
            commands: Vec::new(),
        });
        self.enter_flight_at(pose, start);
        self.author_preview = None;
        self.author_status = Some(format!(
            "Průlet připraven od {}. Spusťte záznam.",
            text::seconds(start)
        ));
    }

    fn start_flight_recording(&mut self) {
        let Some(session) = &mut self.flight_session else {
            return;
        };
        if session.recording {
            return;
        }
        session.recording = true;
        session.idle = 0.0;
        let start = session.start;
        self.author_pose = session.pose;
        self.scene_time = start;
        self.playing = false;
        self.follow_end = false;
        self.author_status = Some("Nahrává se průlet.".to_string());
    }

    fn finish_flight(&mut self) {
        self.flush_flight_idle();
        let Some(session) = self.flight_session.clone() else {
            return;
        };
        let mut body = Vec::with_capacity(session.commands.len() + 2);
        body.push(Self::pose_command(session.start_pose));
        body.extend(session.commands.iter().cloned());
        if session.open_stroke {
            body.push(Command::EndStroke);
        }
        let flight = Command::Flight {
            name: session.name.clone(),
            start: session.start,
            layer: session.layer.clone(),
            body: authoring::statements(body),
        };
        let mut editor = self.editor_model.clone();
        if let Err(error) = editor.append(flight) {
            self.author_status = Some(editor_error_message(error));
            return;
        }
        // A block that does not compile is never reported as saved.
        if let Err(error) = compile_source(editor.source()) {
            self.author_status = Some(format!("Průlet nejde sestavit:\n{error}"));
            return;
        }
        self.flight_session = None;
        self.commit_editor_model(editor, None);
        self.author_pose = self.timeline.end_pose();
        self.scene_time = self.timeline.scene_end();
        self.author_preview = None;
        self.author_status = Some(format!("Průlet {} uložen.", session.name));
        if session.entered_flight {
            // Back in the editor: the finished flight can be selected and edited
            // on the timeline without another key press writing a command.
            self.exit_flight();
            self.author_status = Some(format!("Průlet {} uložen.", session.name));
        }
    }

    fn discard_flight(&mut self) {
        let Some(session) = self.flight_session.take() else {
            return;
        };
        self.author_pose = self.timeline.end_pose();
        self.scene_time = self.scene_time.min(self.timeline.scene_end());
        self.author_preview = None;
        self.author_status = Some(format!(
            "Průlet {} zahozen, program zůstal beze změny.",
            session.name
        ));
        if session.entered_flight {
            self.exit_flight();
            self.author_status = Some(format!(
                "Průlet {} zahozen, program zůstal beze změny.",
                session.name
            ));
        }
    }

    fn view_basis(&self) -> ViewBasis {
        if self.flying {
            ViewBasis::first_person_look(
                self.author_pose.position,
                self.author_pose.heading,
                self.author_pose.right,
                self.look.x,
                self.look.y,
            )
        } else {
            ViewBasis::from_camera(&self.camera)
        }
    }

    fn start_looking(&mut self) {
        if !self.flying || self.looking || self.author_dialog.is_some() {
            return;
        }
        self.looking = true;
    }

    fn stop_looking(&mut self) {
        self.looking = false;
        self.look = glam::Vec2::ZERO;
    }

    fn look_by(&mut self, delta: glam::Vec2) {
        if !self.looking {
            return;
        }
        self.look.x += delta.x * LOOK_RADIANS_PER_PIXEL;
        self.look.y =
            (self.look.y - delta.y * LOOK_RADIANS_PER_PIXEL).clamp(-MAX_LOOK_PITCH, MAX_LOOK_PITCH);
    }

    fn start_steering(&mut self) {
        if !self.flying || self.steering || self.author_dialog.is_some() {
            return;
        }
        if self
            .flight_session
            .as_ref()
            .is_some_and(|session| !session.recording)
        {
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
        if self.flight_session.is_some() {
            self.flush_flight_idle();
            {
                let Some(session) = self.flight_session.as_mut() else {
                    return Ok(());
                };
                if !session.recording {
                    return Err("Nejdřív spusťte záznam průletu.".to_string());
                }
                session.commands.extend(commands);
            }
            self.author_preview = None;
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

    fn toggle_flight_trail(&mut self) {
        let recording = self
            .flight_session
            .as_ref()
            .is_some_and(|session| session.recording);
        if !recording {
            self.author_status = Some("Nejdřív spusťte záznam průletu.".to_string());
            return;
        }
        self.flush_flight_idle();
        let material = self.author_material.clone();
        let name = self.editor_model.unique_name(TargetKind::Stroke, "flight");
        let Some(session) = &mut self.flight_session else {
            return;
        };
        let open = if session.open_stroke {
            session.commands.push(Command::EndStroke);
            session.open_stroke = false;
            false
        } else {
            session
                .commands
                .push(Command::BeginStroke { name, material });
            session.open_stroke = true;
            true
        };
        self.author_preview = None;
        self.author_status = Some(
            if open {
                "Kreslení tahu: zapnuto"
            } else {
                "Tah ukončen."
            }
            .to_string(),
        );
    }

    fn author_toggle_trail(&mut self) {
        if self.flight_session.is_some() {
            self.toggle_flight_trail();
            return;
        }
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
        if let Some(gesture) = &mut self.author_gesture {
            gesture.advance(dt, mouse);
            self.author_pose = gesture.pose();
        }
        self.advance_flight_session(dt);
        self.refresh_author_preview();
    }

    /// Commands the unfinished gesture would add right now. They are only used
    /// for the preview and for the compiled result on release.
    fn gesture_commands(&self) -> Vec<Command> {
        self.author_gesture
            .as_ref()
            .map(|gesture| gesture.snapshot())
            .unwrap_or_default()
    }

    fn refresh_author_preview(&mut self) {
        let pending = self.gesture_commands();
        if self.flight_session.is_some() {
            self.author_preview = self.flight_preview(&pending);
            return;
        }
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
        let start_pose = gesture.start_pose();
        let pose = gesture.pose();
        let elapsed = gesture.elapsed();
        let steered = gesture.has_steering();
        let direction = gesture.direction();
        self.author_preview = None;
        // A timed flight keeps real time, so a short press there is recorded
        // with its true duration. Only the free-form authoring preset snaps a
        // tap to one unit, and it starts from the pose the tap began with.
        let timed = self.flight_session.is_some();
        let tap = !timed && direction.is_some() && elapsed < authoring::TAP_SECONDS && !steered;
        let (commands, final_pose) = if tap {
            let direction = direction.unwrap();
            (
                vec![authoring::move_tap(direction)],
                start_pose.moved(direction, 1.0),
            )
        } else {
            (gesture.finish(), pose)
        };
        let keep_pose = self.author_capture.is_some() || timed;
        if self.author_insert(commands).is_ok() && keep_pose {
            self.author_pose = final_pose;
            if let Some(session) = &mut self.flight_session {
                session.pose = final_pose;
            }
        }
        if !keep_pose {
            self.author_pose = self.timeline.end_pose();
        }
    }

    fn cancel_gesture(&mut self) {
        let start = self
            .author_gesture
            .as_ref()
            .map(Gesture::start_pose)
            .unwrap_or_else(|| self.author_base_pose());
        self.author_gesture = None;
        self.author_preview = None;
        self.author_pose = start;
        self.author_status = Some("Nedokončený let byl zahozen.".to_string());
    }

    fn author_toggle_recording(&mut self) {
        if self.flight_session.is_some() {
            self.author_status =
                Some("Během průletu se vzor nenahrává; dokončete nebo zahoďte průlet.".to_string());
            return;
        }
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
        if self.author_stroke.is_some()
            || self
                .flight_session
                .as_ref()
                .is_some_and(|session| session.open_stroke)
        {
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
        if self.flight_owns_keyboard() {
            // A text field that still has focus must not eat W or type into the
            // source behind the flight. The dialog check above already ran, so
            // this can never take the keyboard away from a dialog's field.
            if let Some(focused) = ctx.memory(|memory| memory.focused()) {
                ctx.memory_mut(|memory| memory.surrender_focus(focused));
            }
        } else if ctx.wants_keyboard_input() {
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
        // Nothing is flown before the shared clock starts; the preparation
        // phase only shows the layer, the start time and the start position.
        if self
            .flight_session
            .as_ref()
            .is_some_and(|session| !session.recording)
        {
            if key == egui::Key::Escape {
                self.discard_flight();
            }
            return;
        }
        let command = match key {
            egui::Key::A => Some(authoring::yaw_tap(true)),
            egui::Key::D => Some(authoring::yaw_tap(false)),
            egui::Key::ArrowUp => Some(authoring::nose_tap(true)),
            egui::Key::ArrowDown => Some(authoring::nose_tap(false)),
            _ => None,
        };
        if let Some(command) = command {
            // A turn made while flying belongs to that flight, so the live
            // heading changes immediately and the command keeps its place.
            if let Some(gesture) = &mut self.author_gesture {
                match command {
                    Command::Yaw { degrees } => gesture.turn(degrees, 0.0),
                    Command::Pitch { degrees } => gesture.turn(0.0, degrees),
                    _ => {}
                }
                self.author_pose = gesture.pose();
                return;
            }
            let _ = self.author_insert(vec![command.clone()]);
            if self.author_capture.is_some() || self.flight_session.is_some() {
                self.author_pose = rotated_pose(self.author_pose, &command);
                if let Some(session) = &mut self.flight_session {
                    session.pose = self.author_pose;
                }
            } else {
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
                if self.flight_session.is_some() {
                    self.discard_flight();
                } else if self.author_capture.is_some() {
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

    /// Pose a new gesture starts from: the recorded flight while it runs, else
    /// the end of the saved program.
    fn author_base_pose(&self) -> Pose {
        match &self.flight_session {
            Some(session) => session.pose,
            None => self.timeline.end_pose(),
        }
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

fn rotated_pose(pose: Pose, command: &Command) -> Pose {
    match command {
        Command::Yaw { degrees } => pose.yawed(*degrees),
        Command::Pitch { degrees } => pose.pitched(*degrees),
        _ => pose,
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
        Command::Flight {
            name, start, layer, ..
        } => format!("Průlet · {name} · od {} s · {layer}", text::decimal(*start)),
        Command::Pose {
            x,
            y,
            z,
            heading,
            right,
        } => format!(
            "Póza · {} · {} · {} · HEADING {} {} {} · RIGHT {} {} {}",
            text::decimal(*x),
            text::decimal(*y),
            text::decimal(*z),
            text::decimal(heading[0]),
            text::decimal(heading[1]),
            text::decimal(heading[2]),
            text::decimal(right[0]),
            text::decimal(right[1]),
            text::decimal(right[2])
        ),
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
        Command::Effect { name, body } => {
            format!("Efekt · {name} · průletů {}", body.len())
        }
        Command::Place {
            effect,
            start,
            position,
            rotation,
        } => format!(
            "Umístění · {effect} · od {} · {} {} {} · otočení {}°",
            text::seconds(*start),
            text::decimal(position[0]),
            text::decimal(position[1]),
            text::decimal(position[2]),
            text::decimal(*rotation)
        ),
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
            Command::Flight {
                name,
                start,
                layer,
                body,
            } => {
                draw_tile_row(
                    ui,
                    &path,
                    &format!("Průlet · {name} · od {} s · {layer}", text::decimal(*start)),
                    statement.span,
                    selected,
                    active_span,
                    0.0,
                    draft,
                );
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        let mut child_prefix = prefix.clone();
                        draw_tile_tree(ui, body, &mut child_prefix, selected, active_span, draft);
                    });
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
        next_boundary, source_span_char_range, timeline_ruler_time, timeline_ruler_x, App,
        InsertMode, PaletteTile,
    };
    use std::path::PathBuf;
    use wisp_shader_creator::dsl::{Command, Direction, SourceSpan};
    use wisp_shader_creator::persist::PendingAction;
    use wisp_shader_creator::program::Project;
    use wisp_shader_creator::timeline::{evaluate, Pose};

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
    fn dragging_the_playhead_maps_pixels_back_to_scene_time() {
        let ruler = egui::Rect::from_min_size(egui::pos2(10.0, 0.0), egui::vec2(200.0, 20.0));

        assert!((timeline_ruler_time(ruler, 110.0, 5.0) - 2.5).abs() < 1e-5);
        assert_eq!(timeline_ruler_time(ruler, -100.0, 5.0), 0.0);
        assert_eq!(timeline_ruler_time(ruler, 400.0, 5.0), 5.0);
        assert_eq!(timeline_ruler_time(ruler, 50.0, 0.0), 0.0);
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
    fn left_mouse_look_changes_the_view_but_not_the_wisp() {
        let mut app = App::new();
        app.set_project(Project::empty());
        app.enter_flight();
        let pose = app.author_pose;

        app.start_looking();
        app.look_by(glam::Vec2::new(40.0, -20.0));

        assert_eq!(app.author_pose, pose);
        assert!(app.view_basis().forward.dot(pose.heading) < 0.999);

        app.stop_looking();
        assert!((app.view_basis().forward - pose.heading).length() < 1e-5);
        assert!(!app.looking);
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

    fn flight_project() -> Project {
        Project {
            source: r#"LAYER spirala
BEGIN_STROKE coil MATERIAL pulse
REPEAT 24 {
FORWARD 0.25 OVER 0.1
YAW 15
PITCH 2
}
END_STROKE
"#
            .to_string(),
            layer_visibility: vec![wisp_shader_creator::program::LayerVisibility {
                name: "spirala".to_string(),
                visible: true,
            }],
            ..Project::empty()
        }
    }

    fn total_move_distance(app: &App) -> f32 {
        fn sum(statements: &[wisp_shader_creator::dsl::Statement]) -> f32 {
            statements
                .iter()
                .map(|statement| match &statement.command {
                    Command::Move { distance, .. } => distance.abs(),
                    Command::Repeat { body, .. } => sum(body),
                    Command::Flight { body, .. } => sum(body),
                    _ => 0.0,
                })
                .sum()
        }
        sum(&app.editor_model.program().statements)
    }

    #[test]
    fn steering_before_w_never_turns_waiting_into_distance() {
        let mut app = App::new();
        app.set_project(Project::empty());
        app.enter_flight();
        app.start_steering();
        app.raw_mouse = glam::Vec2::new(60.0, 0.0);
        for _ in 0..10 {
            app.advance_authoring(0.1);
        }
        assert!(app.author_pose.heading.dot(glam::Vec3::Y) < 0.999);
        assert!(total_move_distance(&app) < 1e-5);

        app.author_press(egui::Key::W);
        app.advance_authoring(0.1);
        app.author_release(egui::Key::W);
        app.stop_steering();

        assert!(
            (total_move_distance(&app) - 0.1).abs() < 1e-4,
            "only the flown 0.1 s may become distance, got {}",
            total_move_distance(&app)
        );
    }

    #[test]
    fn a_short_tap_during_pattern_recording_moves_exactly_one_step() {
        let mut app = App::new();
        app.set_project(Project::empty());
        app.enter_flight();
        app.author_press(egui::Key::R);
        let start = app.author_pose.position;

        app.author_press(egui::Key::W);
        app.advance_authoring(0.05);
        app.author_release(egui::Key::W);

        let moved = app.author_pose.position.distance(start);
        assert!(
            (moved - 1.0).abs() < 1e-4,
            "the tap is one step, not one step plus the integrated fraction: {moved}"
        );
        let capture = app
            .author_capture
            .as_ref()
            .expect("the pattern is recorded");
        let stored: f32 = capture
            .commands
            .iter()
            .map(|command| match command {
                Command::Move { distance, .. } => distance.abs(),
                _ => 0.0,
            })
            .sum();
        assert!((stored - 1.0).abs() < 1e-4, "stored distance was {stored}");
    }

    #[test]
    fn a_key_turn_during_a_flight_changes_the_live_heading_at_once() {
        let mut app = App::new();
        app.set_project(Project::empty());
        app.enter_flight();
        app.author_press(egui::Key::W);
        app.advance_authoring(0.1);
        let before = app.author_pose.heading;

        app.author_press(egui::Key::A);
        let turned = app.author_pose.heading;
        assert!(
            before.dot(turned) < 0.999,
            "the key turn must change the live heading immediately"
        );

        app.advance_authoring(0.1);
        app.author_release(egui::Key::W);
        assert!(
            app.author_pose.heading.dot(turned) > 0.9999,
            "flying on must not turn the pose again"
        );

        let statements = &app.editor_model.program().statements;
        let yaw_index = statements
            .iter()
            .position(|statement| matches!(statement.command, Command::Yaw { .. }))
            .expect("the turn is saved inside the flight");
        assert!(yaw_index > 0, "the turn follows the flight it interrupted");
        assert!(matches!(
            statements[yaw_index + 1].command,
            Command::Move { .. }
        ));
    }

    #[test]
    fn losing_focus_drops_the_unfinished_gesture_instead_of_saving_it() {
        let mut app = App::new();
        app.set_project(Project::empty());
        app.enter_flight();
        let start = app.author_pose;
        app.author_press(egui::Key::W);
        app.start_steering();
        app.raw_mouse = glam::Vec2::new(40.0, 0.0);
        app.advance_authoring(0.4);
        assert!(app.author_pose.position.distance(start.position) > 0.2);
        let source = app.project.source.clone();

        app.handle_focus_lost();

        assert_eq!(
            app.project.source, source,
            "focus loss must not save a turn"
        );
        assert_eq!(
            app.author_pose, start,
            "the pose returns to the gesture start"
        );
        assert!(!app.steering);
        assert!(app.author_gesture.is_none());
    }

    #[test]
    fn preparing_a_flight_records_nothing_before_the_start_button() {
        let mut app = App::new();
        app.set_project(flight_project());
        let pose = Pose::default();
        app.author_pose = pose;
        app.scene_time = 0.8;
        app.prepare_flight();
        let source = app.project.source.clone();

        app.author_press(egui::Key::W);
        app.start_steering();
        app.advance_authoring(0.3);
        app.author_release(egui::Key::W);
        app.stop_steering();

        assert_eq!(app.project.source, source);
        let session = app.flight_session.as_ref().unwrap();
        assert!(session.commands.is_empty());
        assert!(!session.recording);
        assert_eq!(
            app.author_pose, pose,
            "the pose must not drift before the start"
        );
    }

    #[test]
    fn preparing_a_flight_uses_the_playhead_and_the_authoring_pose() {
        let mut app = App::new();
        app.set_project(flight_project());
        let camera = app.camera.clone();
        let pose = Pose {
            position: glam::Vec3::new(0.0, 0.0, 1.5),
            ..Pose::default()
        };
        app.author_pose = pose;
        app.scene_time = 0.8;

        app.prepare_flight();

        assert!(app.flying);
        assert_eq!(app.author_pose, pose);
        assert_eq!(app.author_pose.position, pose.position);
        let session = app.flight_session.as_ref().unwrap();
        assert!((session.start - 0.8).abs() < 1e-5);
        assert_eq!(session.start_pose, pose);
        assert!(!session.recording);
        assert_eq!(session.layer, "spirala");
        assert_eq!(app.scene_time, 0.8);
        assert_eq!(app.camera.yaw, camera.yaw);
        assert_eq!(app.camera.pitch, camera.pitch);
        assert!(app.timeline.flights().is_empty());
    }

    #[test]
    fn recording_a_flight_inserts_one_block_that_replays_from_source() {
        let mut app = App::new();
        app.set_project(flight_project());
        app.author_pose = Pose {
            position: glam::Vec3::new(0.0, 0.0, 1.0),
            ..Pose::default()
        };
        app.scene_time = 0.8;
        app.prepare_flight();
        app.start_flight_recording();

        // Waiting for the spiral is part of the performance.
        app.advance_authoring(0.2);
        app.author_press(egui::Key::Space);
        app.author_press(egui::Key::W);
        app.advance_authoring(0.3);
        app.author_release(egui::Key::W);
        app.advance_authoring(0.1);
        app.finish_flight();

        assert!(app.flight_session.is_none());
        assert!(
            app.author_status
                .as_deref()
                .unwrap_or("")
                .contains("uložen"),
            "finish must report a real save: {:?}",
            app.author_status
        );
        assert_eq!(app.timeline.flights().len(), 1);
        let flight = &app.timeline.flights()[0];
        assert!((flight.start - 0.8).abs() < 1e-5);
        assert!(
            (flight.end - 1.4).abs() < 1e-3,
            "the flight keeps the recorded 0.6 s, got {}",
            flight.end
        );
        assert!(app.project.source.contains("FLIGHT"));
        assert!(app.project.source.contains("WAIT 0.2"));

        // Both flights and the spiral are visible at the same global time.
        let during = evaluate(&app.timeline, 1.1);
        assert!(during.strokes.iter().any(|stroke| stroke.name == "flight"));
        assert!(during.strokes.iter().any(|stroke| stroke.name == "coil"));
        let before = evaluate(&app.timeline, 0.5);
        assert!(before.strokes.iter().all(|stroke| stroke.name != "flight"));

        // Saving and loading the project restores everything from the source.
        let source = app.project.source.clone();
        let mut reloaded = App::new();
        reloaded.set_project(Project {
            source,
            ..flight_project()
        });
        assert_eq!(reloaded.timeline.flights().len(), 1);
        assert!(
            (reloaded.timeline.flights()[0].end - flight.end).abs() < 1e-4,
            "the reloaded flight must keep its timing"
        );
    }

    #[test]
    fn discarding_a_flight_leaves_the_previous_attempt_untouched() {
        let mut app = App::new();
        app.set_project(flight_project());
        app.scene_time = 0.8;
        app.prepare_flight();
        app.start_flight_recording();
        app.author_press(egui::Key::W);
        app.advance_authoring(0.2);
        app.author_release(egui::Key::W);
        app.finish_flight();
        let after_first = app.project.source.clone();
        app.exit_flight();

        app.author_pose = Pose::default();
        app.scene_time = 1.0;
        app.prepare_flight();
        app.start_flight_recording();
        app.author_press(egui::Key::W);
        app.advance_authoring(0.2);
        app.author_release(egui::Key::W);
        app.discard_flight();

        assert_eq!(app.project.source, after_first);
        assert!(app.flight_session.is_none());
        assert_eq!(app.timeline.flights().len(), 1);
        assert!(
            !app.flying,
            "a flight started from the editor returns to it"
        );
    }

    #[test]
    fn editing_a_flight_start_moves_only_that_flight() {
        let mut app = App::new();
        app.set_project(flight_project());
        app.author_pose = Pose::default();
        app.scene_time = 0.8;
        app.prepare_flight();
        app.start_flight_recording();
        app.advance_authoring(0.2);
        app.author_press(egui::Key::W);
        app.advance_authoring(0.2);
        app.author_release(egui::Key::W);
        app.finish_flight();
        let spiral_pose = app.timeline.pose_at(2.0);
        let flight = app.timeline.flights()[0].clone();

        let path = app
            .editor_model
            .tiles()
            .into_iter()
            .find(|tile| matches!(tile.command, Command::Flight { .. }))
            .expect("the flight is a tile")
            .path;
        let Command::Flight {
            name, layer, body, ..
        } = app
            .editor_model
            .tiles()
            .into_iter()
            .find(|tile| tile.path == path)
            .unwrap()
            .command
        else {
            unreachable!()
        };
        app.edit_tile_command(
            &path,
            Command::Flight {
                name,
                start: 1.3,
                layer,
                body,
            },
        );

        let moved = &app.timeline.flights()[0];
        assert!((moved.start - 1.3).abs() < 1e-5);
        assert!(
            (moved.end - flight.end - (1.3 - flight.start)).abs() < 1e-4,
            "the flight keeps its duration"
        );
        assert_eq!(
            app.timeline.pose_at(2.0),
            spiral_pose,
            "the spiral keeps its shape and timing"
        );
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

    /// The acceptance scenario: a spiral that is still growing while a flight
    /// called `flight` starts at 0.8 s and draws a spark next to it.
    fn app_with_a_recorded_flight() -> App {
        let mut app = App::new();
        app.set_project(flight_project());
        app.author_pose = Pose {
            position: glam::Vec3::new(0.0, 0.0, 1.0),
            ..Pose::default()
        };
        app.scene_time = 0.8;
        app.prepare_flight();
        app.start_flight_recording();
        app.advance_authoring(0.2);
        app.author_press(egui::Key::Space);
        app.author_press(egui::Key::W);
        app.advance_authoring(0.3);
        app.author_release(egui::Key::W);
        app.finish_flight();
        app.exit_flight();
        app
    }

    fn flight_stroke_tile(app: &App) -> (Vec<usize>, String) {
        let tiles = app.editor_model.tiles();
        let flight_path = tiles
            .iter()
            .find(|tile| matches!(tile.command, Command::Flight { .. }))
            .expect("the flight is a tile")
            .path
            .clone();
        let stroke = tiles
            .into_iter()
            .find(|tile| {
                tile.path.starts_with(&flight_path)
                    && matches!(tile.command, Command::BeginStroke { .. })
            })
            .expect("the flight contains a stroke");
        let Command::BeginStroke { name, .. } = stroke.command else {
            unreachable!()
        };
        (stroke.path, name)
    }

    fn temporary_test_directory(tag: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let directory =
            std::env::temp_dir().join(format!("wisp-app-{tag}-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("temporary directory");
        directory
    }

    #[test]
    fn selecting_a_flight_changes_only_the_selection() {
        let mut app = app_with_a_recorded_flight();
        let source = app.project.source.clone();
        let camera_yaw = app.camera.yaw;
        let camera_distance = app.camera.distance;
        app.scene_time = 1.1;

        app.select_flight("flight");

        assert_eq!(app.selected_flights, vec!["flight".to_string()]);
        assert_eq!(app.project.source, source);
        assert_eq!(app.scene_time, 1.1, "selection never moves the playhead");
        assert_eq!(app.camera.yaw, camera_yaw);
        assert_eq!(app.camera.distance, camera_distance);
        assert!(matches!(
            app.editor_model
                .tiles()
                .into_iter()
                .find(|tile| Some(&tile.path) == app.selected_tile.as_ref())
                .map(|tile| tile.command),
            Some(Command::Flight { .. })
        ));
    }

    #[test]
    fn moving_the_spark_is_one_undo_step_and_keeps_the_spiral() {
        let mut app = app_with_a_recorded_flight();
        let start = app.timeline.flights()[0].start;
        let end = app.timeline.flights()[0].end;
        let start_pose = app.timeline.flights()[0].pose_at(start);
        let spiral_pose = app.timeline.pose_at(2.0);
        let source_before = app.project.source.clone();
        let scene_time = app.scene_time;

        app.set_flight_start("flight", 1.2)
            .expect("the move is legal");

        let moved = &app.timeline.flights()[0];
        assert!((moved.start - 1.2).abs() < 1e-5);
        assert!(
            (moved.end - end - (1.2 - start)).abs() < 1e-4,
            "the flight keeps its duration and shape"
        );
        assert_eq!(
            moved.pose_at(moved.start),
            start_pose,
            "moving the start never changes the POSE"
        );
        assert_eq!(
            app.timeline.pose_at(2.0),
            spiral_pose,
            "the spiral keeps its shape and timing"
        );
        assert_eq!(
            app.scene_time, scene_time,
            "a drag never moves the playhead"
        );
        assert!(app.dirty);

        assert!(app.undo(), "the move is one step");
        assert!((app.timeline.flights()[0].start - start).abs() < 1e-5);
        assert_eq!(app.project.source, source_before);
        assert!(app.redo());
        assert!((app.timeline.flights()[0].start - 1.2).abs() < 1e-5);
        assert_eq!(app.timeline.pose_at(2.0), spiral_pose);
    }

    #[test]
    fn finishing_a_flight_is_one_undo_step() {
        let mut app = app_with_a_recorded_flight();
        assert_eq!(app.timeline.flights().len(), 1);

        assert!(app.undo());
        assert!(app.timeline.flights().is_empty());
        assert!(!app.project.source.contains("FLIGHT"));

        assert!(app.redo());
        assert_eq!(app.timeline.flights().len(), 1);
    }

    #[test]
    fn a_move_that_would_run_an_event_before_its_target_is_refused_in_czech() {
        let mut app = App::new();
        app.set_project(Project {
            source: r#"LAYER jiskra
FLIGHT jiskra AT 0.8 LAYER jiskra {
POSE 0 0 1 HEADING 0 1 0 RIGHT 1 0 0
BEGIN_STROKE kometa MATERIAL cyan
FORWARD 0.3 OVER 0.3
END_STROKE
}
AT 1.0 SET STROKE kometa MATERIAL pink
"#
            .to_string(),
            ..Project::empty()
        });
        let before = app.project.source.clone();

        let error = app
            .set_flight_start("jiskra", 1.2)
            .expect_err("the event would run before its stroke exists");

        assert!(
            error.contains("dřív, než tento cíl vznikne"),
            "the refusal must explain itself in Czech: {error}"
        );
        assert_eq!(app.project.source, before);
        assert!((app.timeline.flights()[0].start - 0.8).abs() < 1e-5);
        assert!(!app.history.can_undo(), "a refused move is not a step");
        assert!(app.dirty == false);
    }

    #[test]
    fn a_new_material_is_available_and_never_recolours_the_scene() {
        let mut app = app_with_a_recorded_flight();
        let before = evaluate(&app.timeline, app.timeline.scene_end())
            .strokes
            .iter()
            .map(|stroke| (stroke.name.clone(), stroke.material.clone()))
            .collect::<Vec<_>>();

        app.material_new_name = "chladnouci".to_string();
        app.create_material();

        assert!(app.material_new_error.is_none());
        assert!(app.committed_material("chladnouci").is_some());
        assert!(!app.material_new_open);
        let after = evaluate(&app.timeline, app.timeline.scene_end())
            .strokes
            .iter()
            .map(|stroke| (stroke.name.clone(), stroke.material.clone()))
            .collect::<Vec<_>>();
        assert_eq!(after, before, "creating a material assigns it to nothing");
    }

    #[test]
    fn an_empty_or_duplicate_material_name_is_refused() {
        let mut app = App::new();
        let materials = app.project.materials.len();

        app.material_new_name = "   ".to_string();
        app.create_material();
        assert!(app
            .material_new_error
            .as_deref()
            .unwrap()
            .contains("prázdný"));

        app.material_new_name = "cyan".to_string();
        app.create_material();
        assert!(app
            .material_new_error
            .as_deref()
            .unwrap()
            .contains("existuje"));

        app.material_new_name = "materiál".to_string();
        app.create_material();
        assert!(app
            .material_new_error
            .as_deref()
            .unwrap()
            .contains("diakritiky"));

        assert_eq!(app.project.materials.len(), materials);
    }

    #[test]
    fn copying_a_material_and_assigning_it_touches_only_the_spark() {
        let mut app = app_with_a_recorded_flight();
        let original = app.committed_material("cyan").unwrap().to_string();

        app.copy_material("cyan");
        let copy = app.project.materials.last().unwrap().name.clone();
        assert_eq!(copy, "cyan_kopie");
        assert_eq!(
            app.committed_material(&copy),
            Some(original.as_str()),
            "a copy keeps the exact source of the original"
        );

        app.material_drafts.insert(
            copy.clone(),
            "color = vec3(0.2, 0.4, 0.9);\nemission = 1.0;".to_string(),
        );
        assert!(app.commit_material(&copy));

        let (path, stroke_name) = flight_stroke_tile(&app);
        app.edit_tile_command(
            &path,
            Command::BeginStroke {
                name: stroke_name.clone(),
                material: copy.clone(),
            },
        );

        let scene = evaluate(&app.timeline, app.timeline.scene_end());
        assert_eq!(scene.stroke_material(&stroke_name), copy);
        assert_eq!(
            scene.stroke_material("coil"),
            "pulse",
            "the spiral keeps its own material"
        );
        assert_eq!(app.timeline.pose_at(2.0), app.timeline.pose_at(2.0));
    }

    #[test]
    fn an_invalid_material_draft_never_replaces_the_working_rule() {
        let mut app = App::new();
        let before = app.committed_material("cyan").unwrap().to_string();
        app.material_drafts.insert(
            "cyan".to_string(),
            "color = vec3(missing, 0.0, 0.0);\nemission = 1.0;".to_string(),
        );

        assert!(!app.commit_material("cyan"));

        assert_eq!(app.committed_material("cyan"), Some(before.as_str()));
        assert_eq!(
            app.material_registry
                .get("cyan")
                .map(|rule| rule.source.clone()),
            Some(before)
        );
        assert!(app.material_errors.contains_key("cyan"));
        assert!(!app.dirty, "an invalid rule is never reported as saved");
        assert!(
            app.has_unsaved_work(),
            "but the unfinished draft must not vanish silently"
        );
    }

    #[test]
    fn saving_a_variant_and_reopening_both_keeps_the_original() {
        let directory = temporary_test_directory("variant");
        let original = directory.join("original.json");
        let variant = directory.join("variant.json");
        let mut app = app_with_a_recorded_flight();
        let original_source = app.project.source.clone();

        app.save_to_path(&original).expect("save the original");
        assert!(!app.dirty);
        assert_eq!(
            app.project_path.as_deref(),
            Some(original.as_path()),
            "the active path follows a successful save"
        );

        app.set_flight_start("flight", 1.3).expect("move the spark");
        app.copy_material("cyan");
        app.save_to_path(&variant).expect("save the variant as…");
        assert_eq!(app.project_path.as_deref(), Some(variant.as_path()));

        let mut reopened_original = App::new();
        reopened_original
            .open_project(&original)
            .expect("open the original");
        assert_eq!(reopened_original.project.source, original_source);
        assert!((reopened_original.timeline.flights()[0].start - 0.8).abs() < 1e-5);
        assert_eq!(reopened_original.project.materials.len(), 3);
        assert!(!reopened_original.dirty);

        let mut reopened_variant = App::new();
        reopened_variant
            .open_project(&variant)
            .expect("open the variant");
        assert!((reopened_variant.timeline.flights()[0].start - 1.3).abs() < 1e-5);
        assert_eq!(reopened_variant.project.materials.len(), 4);
        assert_eq!(
            reopened_variant.project_path.as_deref(),
            Some(variant.as_path())
        );

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_broken_project_file_leaves_the_open_scene_and_path_untouched() {
        let directory = temporary_test_directory("broken");
        let path = directory.join("broken.json");
        std::fs::write(&path, "{ this is not a project }").expect("write the broken file");
        let mut app = app_with_a_recorded_flight();
        let source = app.project.source.clone();
        let path_before = app.project_path.clone();

        assert!(app.open_project(&path).is_err());

        assert_eq!(app.project.source, source);
        assert_eq!(app.project_path, path_before);
        assert!(app.project_io_error.is_some());

        // A parseable project with a source that does not compile is refused
        // before the open scene is replaced, too.
        let unbuildable = directory.join("unbuildable.json");
        let mut project = flight_project();
        project.source = "WAIT 1\nEND_STROKE".to_string();
        std::fs::write(
            &unbuildable,
            serde_json::to_string(&project).expect("serialize"),
        )
        .expect("write the unbuildable file");
        assert!(app.open_project(&unbuildable).is_err());
        assert_eq!(app.project.source, source);
        assert_eq!(app.project_path, path_before);

        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn unsaved_work_is_confirmed_before_a_new_project_discards_it() {
        let mut app = app_with_a_recorded_flight();

        app.request_action(PendingAction::NewProject);
        assert!(
            app.pending_action.is_some(),
            "unsaved work must be confirmed first"
        );
        assert_eq!(app.timeline.flights().len(), 1);

        // Cancelling the dialog changes nothing.
        app.pending_action = None;
        assert_eq!(app.timeline.flights().len(), 1);

        app.request_action(PendingAction::NewProject);
        app.finish_action();
        assert!(app.pending_action.is_none());
        assert!(app.project.source.is_empty());
        assert!(app.timeline.flights().is_empty());
    }

    #[test]
    fn a_failed_save_keeps_the_project_unsaved_and_keeps_the_active_path() {
        let directory = temporary_test_directory("failsave");
        let blocked = directory.join("blocked.json");
        std::fs::create_dir(&blocked).expect("a directory in place of a file");
        let mut app = app_with_a_recorded_flight();
        let path_before = app.project_path.clone();

        assert!(app.save_to_path(&blocked).is_err());

        assert!(app.dirty, "a failed save must never look saved");
        assert_eq!(app.project_path, path_before);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_clean_project_discards_without_a_prompt() {
        let mut app = App::new();
        app.request_action(PendingAction::Quit);
        assert!(app.pending_action.is_none());
        assert!(app.exit_requested);
    }

    fn headless_frame(app: &mut App, events: Vec<egui::Event>) {
        let ctx = app.context.clone();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            app.handle_authoring_input(ctx);
        });
    }

    fn key_pressed(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }
    }

    #[test]
    fn a_recording_flight_takes_the_keyboard_from_a_focused_text_field() {
        let mut app = App::new();
        app.set_project(flight_project());
        app.scene_time = 0.8;
        app.prepare_flight();
        app.start_flight_recording();
        // The author was typing in the source editor before starting.
        app.context
            .memory_mut(|memory| memory.request_focus(egui::Id::new("some_text_field")));
        assert!(app.context.wants_keyboard_input());

        headless_frame(&mut app, vec![key_pressed(egui::Key::W)]);

        assert!(
            app.context.memory(|memory| memory.focused()).is_none(),
            "the recording owns the keyboard, so no field may keep focus"
        );
        assert!(
            app.author_gesture.is_some(),
            "W must start flying, not type into the editor"
        );
        let start = app.author_pose.position;
        app.advance_authoring(0.2);
        assert!(app.author_pose.position.distance(start) > 0.1);
    }

    #[test]
    fn finishing_a_flight_returns_to_the_editor_without_writing_more_commands() {
        let mut app = App::new();
        app.set_project(flight_project());
        app.scene_time = 0.8;
        app.prepare_flight();
        app.start_flight_recording();
        app.author_press(egui::Key::W);
        app.advance_authoring(0.2);
        app.author_release(egui::Key::W);

        app.finish_flight();

        assert!(!app.flying, "a finished flight returns to the editor");
        assert!(app.flight_session.is_none());
        let source = app.project.source.clone();

        // The fresh card can be selected without another command appearing.
        app.select_flight("flight");
        headless_frame(&mut app, vec![key_pressed(egui::Key::W)]);
        app.advance_authoring(0.2);

        assert_eq!(app.project.source, source);
        assert_eq!(app.selected_flights, vec!["flight".to_string()]);
    }

    #[test]
    fn an_unfinished_flight_counts_as_unsaved_work() {
        let mut app = App::new();
        app.set_project(flight_project());
        assert!(!app.has_unsaved_work());

        app.prepare_flight();
        assert!(
            app.has_unsaved_work(),
            "an in-progress flight must not vanish silently"
        );

        app.discard_flight();
        assert!(!app.has_unsaved_work());
    }

    /// The acceptance scene of this milestone: five seconds of content and a
    /// flight that lasts two seconds.
    fn two_second_flight_app() -> App {
        let mut app = App::new();
        app.set_project(Project {
            source: r#"WAIT 5

FLIGHT jiskra AT 0.8 LAYER ink {
    POSE 0 0 1 HEADING 0 1 0 RIGHT 1 0 0
    WAIT 2
}
"#
            .to_string(),
            ..Project::empty()
        });
        app
    }

    fn ruler_for_drags() -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(0.0, 700.0), egui::vec2(1000.0, 34.0))
    }

    /// Press on the bar, hold the pointer past the right edge, then release.
    /// Nothing may be written before the release and the playhead never moves.
    #[test]
    fn dragging_a_flight_past_the_end_of_the_scene_moves_only_its_start() {
        let mut app = two_second_flight_app();
        let ruler = ruler_for_drags();
        let scene_end = app.timeline.scene_end();
        let start = app.timeline.flights()[0].start;
        let playhead = app.scene_time;
        let view = app.timeline_view_end;

        app.begin_flight_drag("jiskra", start, timeline_ruler_x(ruler, start, view), 300.0);
        for _ in 0..6 {
            app.drag_flight_to(ruler, ruler.right() + 40.0);
        }
        let drag = app.flight_drag.clone().expect("the drag is still running");
        assert!(
            drag.proposed_start > scene_end,
            "the bar must travel past the end of the content: {}",
            drag.proposed_start
        );
        assert!(
            app.timeline_view_end > view,
            "the ruler must grow room behind the content"
        );
        assert_eq!(app.scene_time, playhead, "a drag never moves the playhead");
        assert_eq!(app.timeline.flights()[0].start, start);
        assert!(!app.history.can_undo(), "nothing is written before release");

        // Move a little left so the grabbed point lands exactly on 8 s.
        let target_x =
            ruler.left() + 8.0 / app.timeline_view_end * ruler.width() + drag.grab_offset;
        app.drag_flight_to(ruler, target_x);
        let proposed = app
            .flight_drag
            .as_ref()
            .expect("still dragging")
            .proposed_start;
        assert!((proposed - 8.0).abs() < 1e-3, "proposed {proposed}");
        // The preview keeps its pixel offset to the cursor while the range grows.
        let drawn = timeline_ruler_x(ruler, proposed, app.timeline_view_end);
        assert!(
            (drawn - (target_x - drag.grab_offset)).abs() < 0.5,
            "the bar jumped under the cursor: {drawn}"
        );

        app.finish_flight_drag().expect("the move is legal");
        let moved = &app.timeline.flights()[0];
        assert!((moved.start - 8.0).abs() < 1e-3);
        assert!((moved.end - 10.0).abs() < 1e-3);
        assert!((app.timeline.scene_end() - 10.0).abs() < 1e-3);
        assert_eq!(app.scene_time, playhead);
        assert!(app.dirty);

        assert!(app.undo());
        assert!((app.timeline.flights()[0].start - start).abs() < 1e-5);
        assert!((app.timeline.scene_end() - scene_end).abs() < 1e-5);
    }

    #[test]
    fn escape_during_a_drag_changes_nothing() {
        let mut app = two_second_flight_app();
        let ruler = ruler_for_drags();
        let source = app.project.source.clone();
        let start = app.timeline.flights()[0].start;
        let scene_end = app.timeline.scene_end();

        app.begin_flight_drag("jiskra", start, 100.0, 120.0);
        for _ in 0..6 {
            app.drag_flight_to(ruler, ruler.right() + 40.0);
        }
        app.cancel_flight_drag();

        assert!(app.flight_drag.is_none());
        assert_eq!(app.project.source, source);
        assert_eq!(app.timeline.flights()[0].start, start);
        assert_eq!(app.timeline.scene_end(), scene_end);
        assert!(!app.history.can_undo(), "Esc is not an undo step");
    }

    #[test]
    fn the_field_and_the_drag_land_on_the_same_flight() {
        let mut app = two_second_flight_app();
        let ruler = ruler_for_drags();
        // Both ways of moving must land on the same time from the same ruler.
        let view = 10.0;
        app.timeline_view_end = view;
        let start = app.timeline.flights()[0].start;
        app.begin_flight_drag("jiskra", start, timeline_ruler_x(ruler, start, view), 100.0);
        let grab = app.flight_drag.as_ref().unwrap().grab_offset;
        app.drag_flight_to(
            ruler,
            ruler.left() + 8.0 / app.timeline_view_end * ruler.width() + grab,
        );
        app.finish_flight_drag().unwrap();
        let dragged = app.timeline.flights()[0].clone();

        let mut typed = two_second_flight_app();
        typed
            .set_flight_start("jiskra", 8.0)
            .expect("the field takes the same value");
        let typed_flight = typed.timeline.flights()[0].clone();

        assert!((dragged.start - typed_flight.start).abs() < 1e-3);
        assert!((dragged.end - typed_flight.end).abs() < 1e-3);
        assert_eq!(
            dragged.pose_at(dragged.start),
            typed_flight.pose_at(typed_flight.start)
        );
    }

    fn effect_demo_app() -> App {
        let mut app = App::new();
        app.set_project(Project {
            source: wisp_shader_creator::program::SPIRAL_AND_SPARK_FLIGHTS.to_string(),
            ..Project::empty()
        });
        app
    }

    fn app_with_effect() -> App {
        let mut app = effect_demo_app();
        app.selected_flights = vec!["spirala".to_string(), "jiskra".to_string()];
        app.effect_name = "kouzlo".to_string();
        app.effect_origin = ["0".to_string(), "0".to_string(), "0".to_string()];
        app.create_effect_from_selection();
        assert!(app.effect_error.is_none(), "{:?}", app.effect_error);
        app
    }

    #[test]
    fn creating_an_effect_keeps_the_scene_and_is_one_undo_step() {
        let mut app = effect_demo_app();
        let before = evaluate(&app.timeline, 1.2);
        let scene_end = app.timeline.scene_end();
        let steps = app.history.len();

        app.selected_flights = vec!["spirala".to_string(), "jiskra".to_string()];
        app.effect_name = "kouzlo".to_string();
        app.effect_origin = ["0".to_string(), "0".to_string(), "0".to_string()];
        app.create_effect_from_selection();

        assert!(app.effect_error.is_none());
        assert_eq!(app.editor_model.effect_names(), vec!["kouzlo".to_string()]);
        assert_eq!(app.timeline.flights().len(), 2);
        assert_eq!(app.timeline.scene_end(), scene_end);
        let after = evaluate(&app.timeline, 1.2);
        assert_eq!(
            after.strokes.len(),
            before.strokes.len(),
            "the assembly must not be drawn twice"
        );
        for (placed, original) in after.strokes.iter().zip(before.strokes.iter()) {
            assert_eq!(placed.name, original.name);
            for (a, b) in placed.vertices.iter().zip(original.vertices.iter()) {
                assert!(a.position.distance(b.position) < 1e-4);
            }
        }
        assert_eq!(app.history.len(), steps + 1);
        assert!(app.undo());
        assert!(app.editor_model.effect_names().is_empty());
        assert_eq!(app.timeline.flights().len(), 2);
        assert!(!app.dirty);
    }

    #[test]
    fn inserting_a_placement_and_moving_it_are_separate_undo_steps() {
        let mut app = app_with_effect();
        let first_start = app
            .timeline
            .flight_by_key("kouzlo#0/spirala")
            .unwrap()
            .start;
        let first_pose = app
            .timeline
            .flight_by_key("kouzlo#0/jiskra")
            .unwrap()
            .pose_at(1.0);

        app.insert_effect_placement("kouzlo");
        assert!(app.effect_error.is_none(), "{:?}", app.effect_error);
        assert_eq!(app.timeline.flights().len(), 4);
        let second_start = app
            .timeline
            .flight_by_key("kouzlo#1/spirala")
            .unwrap()
            .start;
        assert!(second_start > 2.0);

        app.set_flight_start("kouzlo#1/spirala", second_start + 2.0)
            .expect("a placement moves as a whole");
        assert!(
            (app.timeline
                .flight_by_key("kouzlo#1/spirala")
                .unwrap()
                .start
                - second_start
                - 2.0)
                .abs()
                < 1e-4
        );
        assert_eq!(
            app.timeline
                .flight_by_key("kouzlo#0/spirala")
                .unwrap()
                .start,
            first_start,
            "the first placement stayed where it was"
        );
        assert_eq!(
            app.timeline
                .flight_by_key("kouzlo#0/jiskra")
                .unwrap()
                .pose_at(1.0),
            first_pose
        );

        assert!(app.undo());
        assert!(
            (app.timeline
                .flight_by_key("kouzlo#1/spirala")
                .unwrap()
                .start
                - second_start)
                .abs()
                < 1e-4
        );
        assert!(app.undo());
        assert!(app.timeline.flight_by_key("kouzlo#1/spirala").is_none());
        assert_eq!(app.timeline.flights().len(), 2);
        assert!(app.undo());
        assert!(app.editor_model.effect_names().is_empty());
    }

    #[test]
    fn a_project_with_effects_survives_save_and_reopen() {
        let mut app = app_with_effect();
        app.insert_effect_placement("kouzlo");
        let directory =
            std::env::temp_dir().join(format!("wisp-app-effect-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("kouzlo.json");
        app.save_to_path(&path).expect("the project is written");
        assert!(!app.dirty);

        let mut reopened = App::new();
        reopened.open_project(&path).expect("the project opens");
        assert_eq!(reopened.project.source, app.project.source);
        assert_eq!(reopened.timeline.flights().len(), 4);
        assert!(reopened.timeline.flight_by_key("kouzlo#1/jiskra").is_some());

        std::fs::remove_file(&path).ok();
        std::fs::remove_dir(&directory).ok();
    }

    #[test]
    fn the_effects_panel_renders_with_placements() {
        let mut app = app_with_effect();
        app.insert_effect_placement("kouzlo");
        let context = app.context.clone();
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 900.0),
                )),
                ..Default::default()
            };
            let _ = context.run(input, |ctx| app.ui(ctx));
        }
        assert!(app.effect_error.is_none(), "{:?}", app.effect_error);
    }

    #[test]
    fn a_selection_without_a_name_is_refused_in_czech() {
        let mut app = effect_demo_app();
        app.effect_name = "kouzlo".to_string();
        app.create_effect_from_selection();
        assert!(app
            .effect_error
            .as_deref()
            .unwrap()
            .contains("Vyberte průlety"));
        assert!(!app
            .editor_model
            .effect_names()
            .iter()
            .any(|name| name == "kouzlo"));
    }
}
