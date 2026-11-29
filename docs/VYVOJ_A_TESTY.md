# Vývoj a testy

## Požadavky

- Rust toolchain s podporou edition 2021.
- Nativní desktopové prostředí a WGPU backend pro spuštění okna.
- Winit 0.30.9, WGPU 0.20.1, egui/egui-wgpu 0.28.1 a glam 0.29.2.
- Přesné přímé a tranzitivní verze závislostí jsou v `Cargo.toml` a
  `Cargo.lock`.

## Běžné příkazy

```powershell
cargo fmt --all -- --check
cargo check
cargo test
cargo run
```

První tři příkazy lze spustit bez GPU. `cargo run` otevírá nativní okno;
automatický test úspěšného sestavení neověří pixelový výsledek ani kompletní
myší/klávesnicí ovládaný scénář.

## Testované oblasti

- `tests/dsl.rs`: příkazy, vnořené repeat, desetinné hodnoty, limity a
  diagnostiky parseru.
- `tests/timeline.rs`: Late Spark, Helix, GOTO, event timing, stejný čas,
  zpětný seek, vrstvy, zlomkové pohyby, částečná cesta a arc-length.
- `tests/editor.rs`: AST tiles, vnořené cesty, source spans, invalid draft,
  přesun/mazání, vlastní zlomková pole a sestavení Late Spark tile operacemi.
- `tests/material.rs`: jazyk výrazů, odmítnutí nepodporované syntaxe, validní
  WGSL a zachování posledního materiálu.
- `tests/renderer.rs` a renderer unit tests: barva viewportu, data geometrie,
  věk, stroke coordinates, filtrování vrstev a shader validation.
- `tests/viewport.rs`: fit bounds, omezený zoom, render-safe meze kamery a
  nezměněné souřadnice scény.
- `tests/editor_actions.rs`: projekty obou ukázek, JSON round-trip, nastavení
  kamery a pomocné operace.
- Unit tests v `src/main.rs`: zachování posledního AST u neplatného timeline
  návrhu, Unicode source-span výběr, souřadnice kliknutí, timeline ruler a
  odmítnutí neplatného projektu/kamery.

## Struktura

```text
src/
  dsl.rs       AST, parser, limity a zdrojové diagnostiky
  editor.rs    kanonický program a AST-backed tile operations
  timeline.rs  kompilace, vyhodnocení a seek
  material.rs  typed expression parser, WGSL a Naga validation
  renderer.rs  WGPU viewport a egui integrace
  viewport.rs  kamera a fit bounds
  program.rs   project model a ukázky
  main.rs      nativní UI a workflow aplikace
shaders/
  scene.wgsl   WGPU scene shader template
tests/
  dsl.rs
  editor.rs
  editor_actions.rs
  material.rs
  renderer.rs
  timeline.rs
  viewport.rs
```

## Změna DSL, timeline nebo materiálů

Parser, kompilátor timeline, editor model a material expression compiler
zůstávají nezávislé na nativním okně. Pro změnu chování:

1. Přidejte cílený test pro požadovaný vstup/výstup nebo hraniční stav.
2. Spusťte odpovídající testovací cíl.
3. Implementujte nejmenší změnu v příslušném modulu.
4. Spusťte testovací cíl, poté `cargo fmt --all -- --check`, `cargo check` a
   celé `cargo test`.
5. Aktualizujte uživatelskou nebo DSL dokumentaci, pokud se mění pozorované
   chování.

## Projektový JSON

Verze 1 ukládá zdroj, materiálová pravidla, viditelnost vrstev a kameru. Nové
neznámé verze se odmítají; pokud se schéma rozšíří o povinné pole, zajistěte
zpětnou kompatibilitu nebo zvyšte verzi. Neplatný načtený projekt nesmí změnit
otevřený projekt.
