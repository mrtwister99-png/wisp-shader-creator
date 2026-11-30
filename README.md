# Wisp Shader Creator

Wisp Shader Creator is a native Rust desktop editor for building animated
drawings with a small, validated command language and typed material rules.
The current release is **Wisp 1.2 (Phase 3)**, which adds keyboard and
first-person authoring on top of **Wisp 1.1**: the complete Late Spark can be
built from command tiles without typing DSL, the user interface is Czech, and
every DSL command has a full inspector form.

## Run

Install the Rust toolchain, then run in the repository root:

```powershell
cargo run
```

## Build The Late Spark with tiles

The user interface is Czech. Start from an empty project and add the tiles
below; each one is then edited in **Vlastnosti karty** on the right:

1. **Nový projekt** — empty program, standard `cyan`/`pink`/`pulse` materials.
2. **Vrstva** — rename it to `ink`.
3. **Přesun na** — set X = 0, Y = 0, Z = 8.
4. **Bod** — default name `origin`, material `cyan`.
5. **Tah** — default name `ribbon`, material `cyan`; a stroke is one group.
6. Select **Tah**, choose **Přidat dovnitř**, click **Pohyb** and set Dolů,
   distance 10, duration 2 s.
7. Select **Tah** again, choose **Vložit za**, click **Událost** and set
   **O … dříve** 1,5 s → Bod `origin` → `pink`.
8. Select that event, click **Událost** again and set **V čase** 1,5 s →
   Tah `ribbon` → `pulse`.
9. **Čekat** — set duration to 3 s.

Together these tiles reproduce the sample's drawing and timing without typing
DSL. Numeric fields accept a decimal comma or a dot; the source always uses a
dot.

Insertion is explicit: **Vložit za**, **Přidat dovnitř** for a group, or
**Přidat na konec** even when another tile is selected. Reordering uses **↑ /
↓** or **Alt+↑ / Alt+↓**, deletion uses **−** or **Delete**; a stroke moves and
deletes as one group. Clicking a tile selects its source range, and placing the
cursor on a valid command selects the matching tile. Tile edits, valid text
edits, and preview state stay synchronized; invalid edits retain the last valid
preview and offer **Vrátit poslední platný kód**. A rejected tile action leaves
the valid program untouched and explains the problem next to the palette.

The built-in **Late Spark** and **Neon Helix** buttons load complete examples.
Neon Helix uses the `pulse` material. To reverse its travelling light, change
the single `0.4` value in the pulse rule from `time * 0.4` to `time * -0.4`.

## Keyboard and first-person authoring

Two controls in the viewport open authoring. **Psaní příkazy** enables shortcuts
in the ordinary orbit view. **Jsem Wispa** pauses playback, starts at the
compiled end-of-program pose, and flies in first person; **Zpět do editoru**
restores the previous orbit camera and the authoring toggle. Keys are captured
only while the viewport is active and no text field has focus, so source editing,
renaming, the inspector and dialogs behave normally. The current insertion point
is shown as **Zápis:** and never follows a selected tile or the playhead.

| Key | Action | Inserts |
|---|---|---|
| A / D | Turn left / right | `YAW 15` / `YAW -15` |
| ↑ / ↓ | Nose up / down | `PITCH 15` / `PITCH -15` |
| W | Fly forward | tap `FORWARD 1 OVER 1`, hold for continuous flight |
| O / L | Climb / descend | `UP 1 OVER 1` / `DOWN 1 OVER 1` along world Z |
| T | Teleport | `GOTO x y z` dialog, refused inside a trail |
| Space | Start / end trail | a matched `BEGIN_STROKE … END_STROKE` pair |
| Tab | Place a point | uniquely named `POINT` with the selected material |
| X | Wait | `WAIT`, default 1 s |
| V | Layer | `LAYER` using an existing or new name |
| R | Record a pattern | first press captures, second asks for the total count |
| M | Material in time | opens the form in `V čase` → `AT` |
| M, 1 / M, 2 | Material earlier / later | `OFFSET` with a negative / positive duration |
| Esc | Cancel | innermost dialog or capture first, then first person |

A tap is a press shorter than 200 ms; holding flies at one scene unit per second
measured from the press, so a straight two-second hold is roughly
`FORWARD 2 OVER 2`. Curved flight is sampled every 0.1 s, preserving the path
before and after a turn and the total duration. The first translation key owns
the movement until it is released.

In first person the right mouse button steers the Wisp: pull the mouse toward
you to raise the nose, push away to lower it, move left/right to turn. Steering
without W turns in place, steering with W bends the flown path, and releasing
the button keeps the final heading. Vertical pitch is not clamped, so a full
upside-down loop works; the keyboard arrows stay non-inverted. The renderer
hides the Wisp's own marker on the camera.

R records movement, turns, mouse steering, tilt and explicit waits as one
transaction. The second R asks for the total execution count and inserts one
editable `REPEAT` block; each pass starts from the previous pass's pose because
the recorded commands are relative. Capture inside a stroke keeps the repeat
inside that stroke, and cancelling restores the starting pose without touching
earlier work.

Worked example: Mezerník zapne stopu → drž W a pravé tlačítko → táhni myš k sobě
a vykresli smyčku → pusť W → Mezerník ukončí stopu.

## Timeline and inspection

The timeline exposes the compiler's resolved times. Movement spans, material
event markers and the playhead share one scale; clicking a marker pauses
playback and seeks exactly to that event time, even inside a movement.
**Další krok** advances to the next distinct boundary without an epsilon,
**Pauza** freezes shader time as well, and **Sledovat konec** is a persistent
follow mode distinct from the one-shot **Ukázat výsledek**.

The inspector shows the resolved scene time for events, the execution count
and time range for repeated events, and the calculation for relative events
(for example `2,00 s − 1,50 s = čas scény 0,50 s`). Objects created at the same
timestamp must appear before events that modify them in expanded source order;
otherwise the compiler reports a diagnostic.

## Current capabilities

- WGPU-rendered 3D grid, Wisp, points, and strokes with orbit, pan, zoom,
  frame-fit camera controls, plus first-person flight with a shared orientation
  model. Points carry a material-coloured outer ring so the active material is
  visible directly in the drawing.
- Play, Pause, Step, Reset, Instant, Follow End, exact slider scrubbing,
  movement spans, and clickable event markers.
- Czech UI with the fixed design palette `#dedede`, `#5c0000` and `#58bbf5`,
  plus unrestricted artwork colours.
- AST-backed categorized tiles, nested repeat and stroke groups, insertion,
  reordering, deletion, source-range selection, and editable numeric fields.
  Visible point and stroke counts exclude hidden layers.
- Full inspector forms for Vrstva, Přesun na, Bod, Tah, Pohyb, Otočení, Čekat,
  Opakovat and Událost, including target and material selection, with unique
  name generation and atomic renaming.
- Typed material expressions validated as WGSL with Naga; failed edits retain
  the last valid material.
- Layer visibility, Late Spark and Neon Helix examples, and versioned project
  JSON containing source, materials, layer visibility, and camera settings.

## Documentation

- [User guide](docs/UZIVATELSKY_NAVOD.md) — controls, tile walkthrough, and
  current limitations.
- [DSL reference](docs/DSL_REFERENCE.md) — grammar, timeline semantics, limits,
  and material-expression language.
- [Architecture and status](docs/ARCHITEKTURA_A_STAV.md) — module boundaries,
  data flow, and verification status.
- [Phase roadmap](docs/FAZE_A_ROADMAP.md) — Phase 1 and Phase 2 completion
  status and known gaps.
- [Development and tests](docs/VYVOJ_A_TESTY.md) — commands, dependencies,
  test coverage, and the Czech-copy rule.

## Verify

```powershell
cargo fmt --all -- --check
cargo check --locked
cargo test --locked
cargo run
```

The automated suite currently runs 103 tests covering parsing, timeline
evaluation and ordering, editor/model behaviour, material compilation, renderer
renderer data, viewport math, project serialization, and deterministic
keyboard/flight authoring with replay. A successful build does not
replace a hands-on visual check of the native window.

Shortest manual check: run `cargo run`, open **The Late Spark**, click the
0,50 s marker on the timeline, and confirm the ring around `origin` at Z = 8
turns pink.

## Known limitations

- Save and Load use `wisp-project.json` in the current working directory; there
  is no file-picker dialog.
- Text editing supports the full DSL; the tile inspector covers every command,
  but some fields are intentionally limited to the values the DSL accepts.
- Tile mutations canonicalize the AST as source and may remove source comments.
- Material rules use a deliberately restricted expression language rather than
  arbitrary WGSL.
- The native window has not been walked through manually in this environment,
  and nobody flew the loop here with a physical mouse and keyboard; automated
  tests and a successful launch do not prove every DPI, GPU and interaction
  scenario.
