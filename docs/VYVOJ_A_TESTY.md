# Vývoj a testy

## Jazyk rozhraní

Všechny nové uživatelské texty jsou česky. Při úpravě existující obrazovky
přeložte i zbývající anglické uživatelské texty v této obrazovce; nenechávejte
jeden formulář napůl česky a napůl anglicky. Nepřekládejte klíčová slova DSL
(`DOWN`, `OFFSET`, `POINT`, `REPEAT`), identifikátory Rustu, klíče JSON, ID
materiálů ani uživatelské názvy. Čísla v popiscích pište s desetinnou čárkou
(`0,50 s`), ale do DSL a JSON vždy serializujte tečku. Společné pomocníky držte
v `src/text.rs`.

## Požadavky

- Rust toolchain s podporou edition 2021.
- Nativní desktopové prostředí a WGPU backend pro spuštění okna.
- Winit 0.30.9, WGPU 0.20.1, egui/egui-wgpu 0.28.1 a glam 0.29.2.
- Přesné přímé a tranzitivní verze závislostí jsou v `Cargo.toml` a
  `Cargo.lock`.

## Běžné příkazy

```powershell
cargo fmt --all -- --check
cargo check --locked
cargo test --locked
cargo run
```

Aktuální stav: všech 103 testů prochází (lib 10, main 24, authoring 5, dsl 6, editor
15, editor_actions 8, material 6, renderer 1, timeline 23, viewport 5),
`cargo fmt --all -- --check` i `cargo check --locked` jsou čisté a `cargo run`
otevře nativní okno.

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
- `tests/authoring.rs`: plná svislá smyčka a shoda živé a přehrané cesty,
  stejné příkazy při různých snímkových frekvencích, navazování průchodů
  v `REPEAT`, relativní materiálové události a seek zpět k původnímu materiálu.
- `tests/editor_actions.rs`: projekty obou ukázek, JSON round-trip, nastavení
  kamery a pomocné operace.
- Unit tests v `src/main.rs`: bod versus tah, struktura zaznamenaného vzoru,
  odmítnutý přesun uvnitř tahu, obnovení orbitové kamery, invertované řízení
  myší, neinvertované šipky, vlastnictví první překladové klávesy, zrušení
  rozpracovaného gesta, zachování posledního AST u neplatného timeline
  návrhu, Unicode source-span výběr, souřadnice kliknutí, timeline ruler,
  odmítnutí neplatného projektu/kamery, prázdný projekt a české formátování.
- `tests/editor_actions.rs`: přesun příkazů bez ztráty řádků, mazání, JSON
  round-trip kamery, kompilace obou ukázek a render-safe meze kamery.
- `tests/timeline.rs`: navíc pořadí vytvoření/události ve stejném čase,
  resolved časy pro zdrojový rozsah, opakované události, hranice s velmi
  krátkými intervaly a prázdný projekt.

## Struktura

```text
src/
  authoring.rs klávesy, letová gesta, vzory a materiálové události
  dsl.rs       AST, parser, limity a zdrojové diagnostiky
  editor.rs    kanonický program, skupiny a AST-backed tile operations
  timeline.rs  kompilace, pořadí, resolved časy, vyhodnocení a seek
  material.rs  typed expression parser, WGSL a Naga validation
  renderer.rs  WGPU viewport a egui integrace
  viewport.rs  kamera a fit bounds
  program.rs   project model, prázdný projekt a ukázky
  text.rs      české číslo/časové formátování a parsování vstupu
  main.rs      nativní UI, inspektor a workflow aplikace
shaders/
  scene.wgsl   WGPU scene shader template
tests/
  authoring.rs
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

## Checklist před commitem

1. `cargo fmt --all -- --check`
2. `cargo check --locked`
3. `cargo test --locked`
4. Krátký `cargo run` a ověření, že okno jde otevřít a zavřít.

Ruční scénář (stavba Late Spark z dlaždic, seek na 0,50 s, zpětný scrubbing,
let v první osobě skutečnou myší a klávesnicí) zůstává samostatným krokem na
cílovém počítači; automatický test vstupu se nepovažuje za ruční ověření.

## Projektový JSON

Verze 1 ukládá zdroj, materiálová pravidla, viditelnost vrstev a kameru. Nové
neznámé verze se odmítají; pokud se schéma rozšíří o povinné pole, zajistěte
zpětnou kompatibilitu nebo zvyšte verzi. Neplatný načtený projekt nesmí změnit
otevřený projekt.
