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

Aktuální stav: všech 178 testů prochází (lib 21, main 59, authoring 9, dsl 6,
editor 18, editor_actions 8, effect 10, material 11, renderer 1, timeline 29,
viewport 6), `cargo fmt --all -- --check` i `cargo check --locked` jsou čisté.
Nativní okno se v tomto prostředí otevřelo bez chyby v logu, ale ruční průchod
myší a klávesnicí ověřený není.

První tři příkazy lze spustit bez GPU. `cargo run` otevírá nativní okno;
automatický test úspěšného sestavení neověří pixelový výsledek ani kompletní
myší/klávesnicí ovládaný scénář.

## Testované oblasti

- `tests/dsl.rs`: příkazy, vnořené repeat, desetinné hodnoty, limity a
  diagnostiky parseru.
- `src/dsl.rs`: navíc kontrola syntaxe `EFFECT`/`PLACE`, že v efektu jsou jen
  průlety, že `PLACE` odkazuje na existující definici a že se efekty nevnořují.
- `tests/timeline.rs`: Late Spark (včetně kompilace dodaného zdroje s
  `OFFSET -1.5`), Helix, GOTO, event timing, stejný čas, zpětný seek, vrstvy,
  zlomkové pohyby, částečná cesta, arc-length a průlety: vlastní kurzor,
  nezávislé pózy, relativní `REPEAT`/`OFFSET`, sdílený konec scény a
  diagnostiky os, vnoření, duplicit a záporného startu.
- `tests/effect.rs`: vytvoření efektu z výběru, shoda první umístění vs.
  původní scéna (včetně toho, že se nic nevykreslí dvakrát), vzájemné zpoždění
  průletů v druhé kopii, vlastní objekty a `age` v každé kopii, izolace
  materiálové události, odmítnutí skrytých závislostí s českou hláškou,
  round-trip uložení/načtení, beze změny u staršího projektu a shoda dodané
  ukázky s výstupem `effect.rs`.
- `src/main.rs` (testy aplikace): posloupnost stisk → pohyb přes pravý okraj →
  puštění (růst rozsahu, náhled pod kurzorem, nezměněný playhead, Zpět vrátí
  začátek i konec scény), Esc během tažení, shoda pole a tažení, vytvoření
  efektu jako jeden krok historie bez viditelné změny, vložení a posun umístění
  jako samostatné kroky a uložení/otevření projektu s efekty.
- `src/history.rs`: společná historie potvrzených editací, ořez redo větve,
  slučování psaní do jednoho kroku a limit počtu kroků.
- `src/persist.rs`: zápis přes dočasný soubor, zachování poslední funkční kopie
  při chybě, zrušený dialog, volba cesty pro neuložený projekt a název souboru.
- `tests/material.rs`: jazyková pravidla názvů materiálů, jedinečné názvy,
  startovní pravidlo a příklad `chladnouci_jiskra` odvozený od `age`.
- `tests/authoring.rs`: plynulý let, vzorkování po 0,1 s, plná svislá smyčka,
  průběžný náhled rovného letu a regresní test „rovně → zatáčka → rovně“,
  včetně stejného časovaného vstupu s jiným rozložením snímků.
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
  history.rs   společná historie potvrzených editací dokumentu
  persist.rs   souborové operace bez UI, dočasný soubor a volba cesty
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

Souborové operace a historie se testují bez nativního dialogu: `src/persist.rs`
dostává cestu nebo uzavření, které cestu vrátí, a `src/history.rs` pracuje se
snímky dokumentu. Testy proto používají dočasné adresáře a nepotřebují GPU.

Ruční scénář (stavba Late Spark z dlaždic, seek na 0,50 s, zpětný scrubbing,
let v první osobě skutečnou myší a klávesnicí) zůstává samostatným krokem na
cílovém počítači; automatický test vstupu se nepovažuje za ruční ověření.

## Projektový JSON

Verze 1 ukládá zdroj, materiálová pravidla, viditelnost vrstev a kameru. Nové
neznámé verze se odmítají; pokud se schéma rozšíří o povinné pole, zajistěte
zpětnou kompatibilitu nebo zvyšte verzi. Neplatný načtený projekt nesmí změnit
otevřený projekt.
