# Wisp Shader Creator

Wisp Shader Creator is a native Rust desktop editor for building animated
drawings with a small, validated command language and typed material rules.
Phase 1 includes a WGPU 3D viewport, an AST-backed tile editor, timeline
scrubbing, sample projects, and local JSON persistence.

## Run

Install the Rust toolchain, then run in the repository root:

```powershell
cargo run
```

## Build The Late Spark with tiles

The app opens with The Late Spark loaded. For a from-scratch walkthrough,
delete its tiles one by one, then add these palette tiles in order:

1. **Layer ink**
2. **GOTO 0, 0, 8** — select the tile and set its X/Y/Z numeric fields.
3. **Point cyan**
4. **Stroke ribbon ↓10 / 2 s** — inserts a valid Begin/Move/End group atomically;
   select its middle Move tile to edit the distance and duration.
5. **Down 10 / 2 s** is the movement tile inside that group; its fields accept
   custom decimals.
6. **Offset -1.5 point**
7. **AT 1.5 ribbon pulse**
8. **Wait 3 s**

Together these tiles reproduce the sample's drawing and timing without typing
DSL.

Tile insertion happens after the selected tile, or at the end when nothing is
selected. Clicking a tile selects its source range. Tile edits, valid text
edits, and preview state stay synchronized; invalid edits retain the last
valid preview and offer **Revert to last valid source**.

The built-in **Late Spark** and **Neon Helix** buttons load complete examples.
Neon Helix uses the `pulse` material. To reverse its travelling light, change
the single `0.4` value in the pulse rule from `time * 0.4` to `time * -0.4`.

## Current capabilities

- WGPU-rendered 3D grid, Wisp, points, and strokes with orbit, pan, zoom, and
  frame-fit camera controls.
- Play, Pause, Step, Reset, Instant, Follow End, exact slider scrubbing,
  movement spans, and clickable event markers.
- AST-backed categorized tiles, nested repeat paths, insertion, reordering,
  deletion, source-range selection, and editable numeric movement/GOTO fields.
- Typed material expressions validated as WGSL with Naga; failed edits retain
  the last valid material.
- Layer visibility, Late Spark and Neon Helix examples, and versioned project
  JSON containing source, materials, layer visibility, and camera settings.

## Documentation

- [User guide](docs/UZIVATELSKY_NAVOD.md) — controls, tile walkthrough, and
  current limitations.
- [DSL reference](docs/DSL_REFERENCE.md) — grammar, timeline semantics, limits,
  and material-expression language.
- [Architecture and status](docs/ARCHITEKTURA_A_STAV.md) — module boundaries
  and data flow.
- [Phase roadmap](docs/FAZE_A_ROADMAP.md) — completion status and known gaps.
- [Development and tests](docs/VYVOJ_A_TESTY.md) — commands, dependencies, and
  test coverage.

## Verify

```powershell
cargo fmt --all -- --check
cargo check
cargo test
cargo run
```

The automated suite verifies parsing, timeline evaluation, editor/model
behavior, material compilation, renderer data, viewport math, and project
serialization. A successful build does not replace a hands-on visual check of
the native window.

## Known limitations

- Save and Load use `wisp-project.json` in the current working directory; there
  is no file-picker dialog.
- Text editing supports the full DSL. The tile palette provides convenient
  defaults, but not every command has a complete form for editing every field.
- Tile mutations canonicalize the AST as source and may remove source comments.
- Material rules use a deliberately restricted expression language rather than
  arbitrary WGSL.
