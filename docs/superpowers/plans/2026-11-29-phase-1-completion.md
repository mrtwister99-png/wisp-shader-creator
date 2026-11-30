# Phase 1 Completion Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Complete the approved Phase 1 Wisp editor so tiles, source, timeline, materials, viewport, layers, and project files work together end-to-end.

**Architecture:** Keep parsing, timeline evaluation, path generation, and material-rule validation independent of GPU state. Use one parsed program model as the source of truth for both tiles and text; compile its deterministic scene state into the native WGPU viewport. Integrate the parts in the original A–F order because each later subsystem consumes the preceding subsystem's interfaces.

**Tech Stack:** Rust 2021, Winit 0.30, WGPU 0.20, egui, egui-wgpu compatible with WGPU 0.20, glam, WGSL, serde/serde_json.

**Spec:** [Approved Phase 1 prompt](../../../../prompt.txt), especially sections 2–12 and the implementation order. The current status summary is [FAZE_A_ROADMAP.md](../../FAZE_A_ROADMAP.md).

## Global Constraints

- Keep Rust edition 2021 and launch with `cargo run`.
- Use WGPU 0.20.x and Winit 0.30.x; verify egui compatibility before implementation and do not silently change either requested version.
- Do not add Bevy, macroquad, piston, a browser substitute, a second graphics engine, an online service, or external runtime assets.
- Keep parser, timeline evaluator, material-expression validation, and path generation testable without a GPU.
- Use exact editor colors: `#dedede` background/viewport, `#5c0000` burgundy, and `#58bbf5` sky blue; user artwork colors remain unrestricted.
- Render the scene in WGPU with separate WGSL files; do not describe an egui painter projection as a 3D renderer.
- Preserve the last valid source, timeline, and GPU material when an edit or file is invalid; surface a useful diagnostic.
- Do not add decorative controls, claim unfinished behavior as complete, or expand into explicitly out-of-scope export, physics, audio, cloud, node-graph, or arbitrary-GPU-code features.
- Run `cargo fmt --check`, `cargo check`, and `cargo test`; perform and report a native-window visual smoke test when a display/GPU is available.

## Review Focus

1. **Malformed or adversarial repeat input** — nested repeats, missing braces, non-integer/zero/oversized counts, and expansion overflow must return diagnostics without hanging. Test in Task 2 with `repeat_limits_and_brace_errors_are_reported`.
2. **Timed events at object birth and during movement** — negative offsets, targets that do not yet exist, equal-time creation/assignment ordering, and events inside a move must resolve deterministically. Test in Task 3 with `events_resolve_at_birth_and_inside_moves`.
3. **Backward scrubbing after several kinds of state change** — points, strokes, and layer assignments must return to the state at the earlier time and hide future geometry. Test in Task 3 with `backward_seek_restores_geometry_and_materials`.
4. **Invalid material edits or GPU shader compilation** — diagnostics must not replace the last valid material or crash the renderer. Test in Task 5 with `invalid_rule_keeps_last_valid_material`.
5. **Invalid project files and camera data** — failed load must leave the open project and camera unchanged. Test in Task 7 with `invalid_project_load_preserves_open_project`.

---

### Task 1: Verifying the native graphics foundation

**Files:**
- Modify: `Cargo.toml`
- Modify: `Cargo.lock`
- Modify: `src/main.rs`
- Create: `src/renderer.rs`
- Create: `shaders/scene.wgsl`
- Test: native-window smoke test (manual when a display/GPU is available)

**Interfaces:**
- Consumes: the existing Winit application lifecycle and egui UI.
- Produces: a WGPU 0.20 renderer initialized for a Winit 0.30 window; `Renderer::new(...)`, `Renderer::resize(...)`, and `Renderer::render(...)`.

- [ ] **Step 1: Verify the exact dependency pairing.** Set the direct WGPU dependency to `0.20.x`, Winit to `0.30.x`, and select an `egui`/`egui-wgpu` release that depends on the same WGPU generation. If egui-winit cannot support Winit 0.30 with that graphics combination, retain Winit 0.30 and use an explicit input adapter. Do not start editor work until `cargo tree` and a minimal window prove the pairing.
- [ ] **Step 2: Run the compatibility gate.** Run `cargo check`, then `cargo run`. Expected: a native window opens, resizes, accepts text/pointer/wheel input, and an egui control responds. Record any unavailable display/GPU separately from automated build results.
- [ ] **Step 3: Write the failing renderer color test.** Add a renderer test or pure color-conversion test asserting the untouched viewport clear maps to sRGB `#dedede`, with no dark overlay or blue tint.
- [ ] **Step 4: Implement `Renderer` and the light clear pass.** Move graphics setup/rendering out of `main.rs`; keep all required Winit input handling, focus, scaling, resize, and pointer capture working.
- [ ] **Step 5: Run the foundation checks.** Run `cargo fmt --check`, `cargo check`, `cargo test`, and `cargo run`; confirm the background and interactive egui control in the actual window.
- [ ] **Step 6: Commit the verified foundation.**

### Task 2: Parsing the complete drawing language

**Files:**
- Create: `src/dsl.rs`
- Modify: `src/lib.rs`
- Modify: `src/timeline.rs`
- Test: `tests/dsl.rs`

**Interfaces:**
- Consumes: source text and the approved command grammar in the spec.
- Produces: `parse(source: &str) -> Result<Program, Vec<Diagnostic>>`, with `Program`, nested `Statement`, `Command`, `SourceSpan`, and line/column diagnostics. `REPEAT` bodies remain nested in the AST; the parser does not execute them.

- [ ] **Step 1: Write failing parser tests.** Add `parses_all_phase_one_commands_and_nested_repeats`, `supports_comments_and_fractional_numbers`, `rejects_non_finite_numbers_and_negative_durations`, `rejects_goto_inside_open_stroke`, `rejects_duplicate_object_names`, and `repeat_limits_and_brace_errors_are_reported`. Assert the actual AST shape and useful source positions.
- [ ] **Step 2: Run the parser tests and confirm they fail because the parser/model is absent or incomplete.**
- [ ] **Step 3: Implement the AST and parser.** Support `LAYER`, `GOTO`, `POINT`, `BEGIN_STROKE`, `END_STROKE`, movement commands, `YAW`, `PITCH`, `WAIT`, nested `REPEAT`, `AT`, and `OFFSET`; support `#` and `//`; reject non-finite numeric values, negative durations, duplicate names of the same kind, and `GOTO` while a stroke is open. Enforce repeat count `1..=10_000`, maximum expanded command count `100_000`, and geometry cap `250_000` with diagnostics.
- [ ] **Step 4: Run `cargo test --test dsl` and confirm all parser tests pass.**
- [ ] **Step 5: Run `cargo fmt --check` and `cargo check`; commit the parser and tests.**

### Task 3: Deterministic timeline and CPU path evaluation

**Files:**
- Modify: `src/timeline.rs`
- Modify: `src/dsl.rs`
- Test: `tests/timeline.rs`

**Interfaces:**
- Consumes: `Program` from Task 2.
- Produces: `compile(program: &Program) -> Result<Timeline, Vec<Diagnostic>>` and `evaluate(timeline: &Timeline, scene_time: f32) -> SceneState`. Timeline state contains movements, born objects, layer ownership, material events, event boundaries, and complete-path arc-length coordinates.

- [ ] **Step 1: Write failing acceptance tests.** Add `late_spark_matches_all_acceptance_times`, `negative_offset_resolves_from_drawing_cursor`, `events_resolve_at_birth_and_inside_moves`, `backward_seek_restores_geometry_and_materials`, `fractional_movement_interpolates_position`, `partial_segment_reveal_is_continuous`, `stroke_u_uses_total_arc_length`, `layer_events_only_affect_existing_objects_in_that_layer`, `step_includes_event_inside_movement`, and `play_and_instant_reach_identical_final_state`.
- [ ] **Step 2: Run `cargo test --test timeline` and confirm the new acceptance tests fail against the incomplete evaluator.**
- [ ] **Step 3: Implement deterministic compilation.** Keep a sequential drawing cursor separate from scene time; resolve `AT` absolutely and `OFFSET` relative to the cursor; include the latest valid event in scene end; stable-sort equal-time events by expanded source order; reject pre-zero events and targets unavailable at the event time. Ensure `GOTO`, orientation changes, waits, layer events, and object births are represented so seeking reconstructs the same scene state as playback.
- [ ] **Step 4: Implement seek evaluation and path sampling.** Interpolate movement/Wisp position at any time, reveal the exact partial movement segment, preserve `stroke_u` from cumulative full-path distance, and re-evaluate assignments from program history on backward seek. Points use `stroke_u = 0`; age is based on birth time.
- [ ] **Step 5: Run `cargo test --test timeline`; all named acceptance tests must pass, including the complete Late Spark table and backward seek from 3.00 s to 0.25 s.**
- [ ] **Step 6: Run the full `cargo test`; commit the timeline implementation.**

### Task 4: WGPU 3D viewport and camera

**Files:**
- Modify: `src/renderer.rs`
- Modify: `src/main.rs`
- Modify: `src/viewport.rs`
- Create/modify: `shaders/scene.wgsl`
- Test: `tests/viewport.rs`

**Interfaces:**
- Consumes: `SceneState` from Task 3 and the project camera state.
- Produces: a scene renderer accepting a `SceneState`, `Camera`, viewport size, and render target; camera orbit, zoom, pan, and frame-fit helpers remain independent of parser state.

- [ ] **Step 1: Write failing viewport math tests.** Add `frame_drawing_fits_points_strokes_and_movement_endpoints`, `camera_zoom_is_bounded`, and `camera_orbit_does_not_change_scene_coordinates`.
- [ ] **Step 2: Run the viewport tests and confirm the expected framing/coordinate assertions fail.**
- [ ] **Step 3: Implement WGPU scene geometry.** Render grid, continuous path segments, points with a visible rim, and the Wisp silhouette/light. Use exact `#dedede` clear, burgundy contrast, sky-blue movement/playhead accents, and artwork material colors. Ensure the grid does not occlude below-ground geometry.
- [ ] **Step 4: Implement camera controls scoped to the viewport.** Support orbit, wheel zoom, right-drag pan, and Frame Drawing over full geometry bounds; preserve camera state across edits.
- [ ] **Step 5: Run viewport tests and manually verify both sample projects in a native window.** Confirm the complete Late Spark is framed by default and resize/display scaling do not break rendering.
- [ ] **Step 6: Run full checks and commit the viewport.**

### Task 5: Typed material-expression compiler

**Files:**
- Modify: `src/material.rs`
- Modify: `src/renderer.rs`
- Modify: `shaders/scene.wgsl`
- Test: `tests/material.rs`

**Interfaces:**
- Consumes: editable source for one material and per-fragment inputs `time`, `age`, `stroke_u`, and `position`.
- Produces: `compile_rule(source: &str) -> Result<CompiledMaterial, Vec<MaterialDiagnostic>>`; generated WGSL is validated with the Naga version compatible with WGPU 0.20 and only replaces an active material after successful validation.

- [ ] **Step 1: Write failing material tests.** Add `compiles_default_cyan_pink_and_pulse_rules`, `accepts_vec3_let_arithmetic_and_allowlisted_functions`, `rejects_unknown_symbols_and_type_mismatches`, `rejects_disallowed_functions`, and `invalid_rule_keeps_last_valid_material`.
- [ ] **Step 2: Run `cargo test --test material` and confirm failures for the missing expression parser/type checker.**
- [ ] **Step 3: Implement the bounded expression grammar.** Support numeric literals, local `let`, arithmetic, `vec3`, `abs`, `fract`, `smoothstep`, `mix`, and typed assignments to `color: vec3` and `emission: f32`. Reject unsupported syntax and report useful diagnostics.
- [ ] **Step 4: Generate and validate WGSL, then wire compiled materials to the WGPU renderer.** Preserve previous valid pipeline/material on parse, type, or shader validation failure. Do not regenerate path geometry or reset scene time/camera when only a material changes.
- [ ] **Step 5: Verify the exact pulse rule.** Assert changing `time * 0.4` to `time * -0.4` reverses direction; verify stable full-path `stroke_u`, birth-based age, and point `stroke_u = 0`.
- [ ] **Step 6: Run material tests and all crate checks; commit the material compiler.**

### Task 6: Canonical AST-backed tiles and live source synchronization

**Files:**
- Create: `src/editor.rs`
- Modify: `src/dsl.rs`
- Modify: `src/main.rs`
- Test: `tests/editor.rs`

**Interfaces:**
- Consumes: the AST and source spans from Task 2.
- Produces: one canonical `Program` model for text and tiles; `format_program(&Program) -> String`; tile insert/edit/move/delete operations return an updated `Program` and formatted source or diagnostics.

- [ ] **Step 1: Write failing editor tests.** Add `tile_edits_round_trip_through_source`, `source_edits_rebuild_nested_repeat_tiles`, `selected_tile_maps_to_source_span`, `invalid_source_keeps_last_valid_program_and_preview`, `tile_actions_are_blocked_until_invalid_draft_is_reverted`, `move_delete_preserve_valid_program_semantics`, and `tile_fields_accept_custom_distance_and_duration_values`. The last test edits a movement to a non-preset fractional distance and duration (for example `13.75` units over `2.25` seconds), then verifies the values survive AST → source → parse → tile round-trip unchanged.
- [ ] **Step 2: Run `cargo test --test editor` and confirm the canonical editor model is missing.**
- [ ] **Step 3: Implement AST-backed tiles.** Show categorized Move, Draw, Time, and Layers commands with meaningful defaults and typed fields. Movement distance and duration fields must accept custom finite numeric values, including fractional values, rather than restricting users to presets; enforce only the DSL's validity and documented safety limits. Support insertion after selection, reorder by drag/drop and keyboard, delete, nested repeat editing, and source-range selection/highlighting.
- [ ] **Step 4: Implement both synchronization paths.** Tile changes update AST → source → timeline → preview; valid text changes update AST/tiles → timeline → preview. Invalid typed source remains a draft, preserves the last valid result, disables conflicting tile edits, and exposes **Revert to last valid source**.
- [ ] **Step 5: Implement precise preview edit policy.** Preserve camera and current scene time while paused, clamp only if the new scene is shorter, update while playing without resetting, and implement Follow End plus one-shot Instant distinctly.
- [ ] **Step 6: Run editor tests and verify the beginner can build The Late Spark using tile controls without typing DSL; commit the editor.**

### Task 7: Timeline UI, layers, examples, persistence, and documentation

**Files:**
- Modify: `src/main.rs`
- Modify: `src/program.rs`
- Modify: `src/renderer.rs`
- Modify: `README.md`
- Modify: `docs/UZIVATELSKY_NAVOD.md`
- Modify: `docs/DSL_REFERENCE.md`
- Modify: `docs/ARCHITEKTURA_A_STAV.md`
- Modify: `docs/FAZE_A_ROADMAP.md`
- Modify: `docs/VYVOJ_A_TESTY.md`
- Test: `tests/project.rs`, timeline/editor integration tests

**Interfaces:**
- Consumes: completed parser, timeline, renderer, material, and canonical editor from Tasks 1–6.
- Produces: end-to-end transport/timeline/layer/project UI; versioned project save/load; complete and accurate user/developer documentation.

- [ ] **Step 1: Write failing integration tests.** Add `layers_are_independent_and_layer_events_are_time_scoped`, `project_round_trip_preserves_source_materials_layers_and_camera`, `invalid_project_load_preserves_open_project`, `late_spark_and_helix_projects_compile`, and `timeline_markers_seek_to_exact_event_time`.
- [ ] **Step 2: Run the focused tests and confirm the missing integration behavior.**
- [ ] **Step 3: Finish the timeline controls.** Show ruler, playhead, movement spans, event markers and scene diagnostics; clicking a marker seeks to its exact event time. Step advances to the next distinct boundary; Step from zero in Late Spark lands at 0.50 s.
- [ ] **Step 4: Finish layer visibility and time-scoped assignments.** Verify two layers remain isolated; layer events affect only objects already present at that time; point/stroke events override earlier layer assignments and scrubbing backward restores prior state.
- [ ] **Step 5: Finish both samples and project persistence.** Keep the exact editable Late Spark and Neon Helix programs. Save/load versioned source, material rules, layer visibility, and camera; reject unreadable/invalid files without mutating the open project.
- [ ] **Step 6: Update documentation from verified behavior.** README must include the complete tile-only Late Spark walkthrough, the one-number Helix light reversal, run/test instructions, and an explicit current capability/limitation statement.
- [ ] **Step 7: Run all acceptance tests and `cargo fmt --check`, `cargo check`, `cargo test`, and `cargo run`.** Perform the hands-on native-window flow: build Late Spark with tiles, inspect 0.50 s and backward scrub, open/edit Helix, reverse pulse direction, save/reload and compare camera/artwork.
- [ ] **Step 8: Commit the complete Phase 1 implementation after the acceptance checklist passes.**

## Spec Coverage Self-Review

- Design tokens and native stack: Task 1 and Task 4.
- Complete DSL, diagnostics, expansion/geometry limits: Task 2.
- Deterministic drawing cursor, offsets, events, path geometry, seeking, step/play/instant equivalence: Task 3 and Task 7.
- WGPU viewport, exact background, geometry, camera and framing: Task 4.
- Typed editable expressions, WGSL generation/validation/fallback, traveling pulse: Task 5.
- AST-backed tiles, bidirectional source sync, invalid draft behavior, Follow End: Task 6.
- Layer semantics, Late Spark, Neon Helix, save/load, README and final hands-on test: Task 7.
- Explicitly out-of-scope exports, physics, audio, cloud, compositor, node graph, and arbitrary GPU programs remain excluded.
