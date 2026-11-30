# Architektura a stav implementace

## Tok dat

```text
DSL text ──parse──> dsl::Program <──edit── EditorModel / program tiles
                           │
                           └──compile──> Timeline ──evaluate(time)──> SceneState
                                                                    │
Material rules ──typecheck + Naga WGSL validation──> MaterialRegistry
                                                                    │
                                      Renderer + Camera ──WGPU──────┘
```

`EditorModel` udržuje AST a kanonický zdroj. Textové změny se přijmou až po
úspěšném parsování i kompilaci timeline; tile změny projdou stejnou cestou.
Nevalidní text zůstává návrhem v textovém poli, ale nemění poslední validní
AST, projekt, časovou osu, materiál ani vykreslený stav.

## Moduly

### `src/dsl.rs`

Definuje AST, zdrojové rozsahy, diagnostiky a omezený parser příkazů včetně
vnořených `REPEAT` bloků. Vynucuje limity expanze, geometrie a hloubky.

### `src/editor.rs`

Drží kanonický `Program`, formátuje jej zpět do zdroje, vytváří kategorizované
tiles s vnořenými cestami a rozsahem zdroje a poskytuje editaci, vkládání,
přesun, mazání a zachování posledního validního programu. Tah a `Opakovat` jsou
atomické skupiny: `stroke_bounds` určí celý rozsah, přesun i smazání vezmou
celou skupinu a vložení za tah skončí až za `END_STROKE`. `unique_name`
vytváří jednoznačné názvy, `rename_target` atomicky přejmenuje cíl i všechny
odkazy v událostech a odmítne obsazený název.

### `src/timeline.rs`

Kompiluje AST do pohybů, bodů, tahů, událostí a časových hranic. Každý objekt
a událost nese pořadí v rozbaleném zdroji (`order`) a zdrojový rozsah (`span`).
Kompilátor je jediná autorita času: při shodě časů rozhoduje pořadí zdroje,
vytvoření objektu musí předcházet události, která ho mění, a resolved časy
vydává přes `timings_for_span`, `movement_for_span` a `event_times_for_span`.
Evaluace rekonstruuje polohu Wispa, částečný tah a materiály pro libovolný
scénický čas, včetně zpětného seeku a `GOTO`.

### `src/material.rs`

Obsahuje parser a type checker omezených materiálových výrazů, WGSL generování
a Naga validaci. `MaterialRegistry` nahradí aktivní pravidlo pouze po validní
kompilaci; renderer mění shaderovou pipeline pouze po úspěšné přípravě.

### `src/renderer.rs` a `shaders/scene.wgsl`

Vykreslují WGPU scénu (grid, tahy, body, Wisp) a egui UI. Scene shader pracuje
s kamerou a materiálovými pravidly; geometrie nese údaje o narození a
obloukové souřadnici tahu. Viewport je oříznutý na oblast scény.

### `src/viewport.rs`

Obsahuje orbit, zoom bounds, pan, view-projection a fit-to-bounds pomocníky
nezávislé na stavu parseru.

### `src/program.rs`

Definuje serializovatelný projekt verze 1, kameru, viditelnost vrstev,
prázdný projekt `Nový projekt` a ukázkové programy The Late Spark a Neon Helix.

### `src/text.rs`

Společné pomocníky pro české uživatelské texty: formátování desetinné čárky,
sekund, čísel pro DSL/JSON s tečkou a tolerantní parsování vstupu s čárkou i
tečkou.

### `src/main.rs`

Vytvoří Winit okno a spojuje editor, transport, viewport, vrstvy, materiály,
kameru a lokální načítání/ukládání JSON. Pravý inspektor se alokuje před
`CentralPanel`, takže klikání a kolečko v panelu nikdy nepohnou kamerou.
Rozhraní je české; dlaždice se kreslí z klonovaného AST a akce se sbírají jako
`TileAction`, odmítnutá akce se hlásí odděleně od neplatného ručního zdroje.

## Timeline, scéna a kamera

Časová osa odděluje kreslicí kurzor od času událostí. Pohyb interpoluje Wisp a
částečný tah pro libovolný čas; materiálové události jsou znovu vyhodnocené při
zpětném seeku. Timeline UI zobrazuje ruler, pohybové rozsahy a klikatelné
značky událostí. **Step** vybírá další odlišnou hranici.

Kamera používá orbit, zoom, pan, view-projection a rámování podle celého rozsahu
geometrie a pohybů. Její změna nemění souřadnice scény.

## Materiály

Vstupy shaderu zahrnují čas, věk objektu, `stroke_u` a pozici. Body mají
`stroke_u = 0`; souřadnice tahu vycházejí z délky celé cesty. Pulse rule proto
může kreslit pás pohybující se podél tahu. Parser materiálů nepovoluje
libovolný WGSL, jen číselné výrazy, lokální proměnné a allowlist funkcí.

## Projekty

JSON obsahuje verzi, název, zdroj, materiály, viditelnost vrstev a nastavení
kamery. Načítání připravuje a validuje veškerý obsah před aktualizací otevřeného
projektu; neznámá verze, neplatná kamera, zdroj nebo materiál stav projektu
nepřepíše. Soubor je nyní pevně `wisp-project.json` v pracovním adresáři.

## Stav a ověření

Fáze 2 (Wisp 1.1) je implementovaná: prázdný projekt, typovaná paleta, skupiny,
plný inspektor, české texty, pořadí stejných časů a resolved časy. Poslední
běh `cargo fmt --all -- --check`, `cargo check --locked` a
`cargo test --locked` prošel s 85 testy a 0 selháními; `cargo run` otevřel
nativní okno. Ruční myší průchod nebyl proveden.

## Známá omezení

- Inspektor pokrývá všechny příkazy, ale některá pole nabízejí jen hodnoty,
  které DSL přijímá; plná editace zůstává ve zdroji.
- Tile mutace znovu formátuje AST a může odstranit komentáře.
- Save/Load nemají dialog pro výběr cesty.
- Přesouvání dlaždic je řešeno tlačítky a zkratkami, ne drag-and-dropem.
- Automatizované testy nepokrývají ruční vizuální kontrolu v každém DPI a GPU
  backendu; před vydáním je nutný native-window smoke test.
