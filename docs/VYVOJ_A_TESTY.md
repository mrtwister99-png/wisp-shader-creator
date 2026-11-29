# Vývoj a testy

## Požadavky

- Rust toolchain s podporou edition 2021.
- Nativní desktopové prostředí s dostupným WGPU backendem pro spuštění okna.
- Závislosti jsou připnuté v `Cargo.toml`; konkrétní rozlišení tranzitivních
  verzí je v `Cargo.lock`.

Aktuálně připnuté hlavní verze: WGPU 22.1, Winit 0.30.9, egui/egui-wgpu 0.29.1
a glam 0.29.2. Projekt používá kompatibilní integrovanou verzi egui-wgpu; není
to původně navržená kombinace WGPU 0.20.

## Běžné příkazy

```powershell
cargo run
cargo fmt --check
cargo check
cargo test
```

`cargo run` otevírá desktopovou aplikaci. Automatické příkazy neověřují
vykreslení pixelů ani interakce myší v reálném okně.

## Testy

### `tests/timeline.rs`

Obsahuje testy vybraných stavů The Late Spark, odmítnutí chybějícího cíle při
záporném offsetu, stejnočasové události, opakování Helix a vzorků tahu.

### `tests/editor_actions.rs`

Obsahuje testy pomocných operací nad zdrojovými řádky, výpočtu středu/rozsahu
pro Frame drawing, serializace a zpětné kompatibility nastavení kamery.

Tyto testy jsou pouze částí původního akceptačního seznamu. Neprokazují
kompletní správnost UI, shaderu, časové osy ani vizuálního výsledku.

## Struktura repozitáře

```text
src/
  main.rs       nativní okno, UI, vstupy, kamera a ukládání
  program.rs    projektová data, příklady a operace se zdrojovými řádky
  timeline.rs   parser DSL, kompilace a evaluator času
  material.rs   výchozí textová pravidla a základní kontrola
  viewport.rs   pomocný výpočet rámování obsahu
shaders/
  viewport.wgsl samostatný soubor shaderu (zatím není zapojen do scény)
tests/
  editor_actions.rs
  timeline.rs
docs/
  návody, DSL, architektura, stav fází a vývoj
```

## Změna DSL nebo časové osy

Parser a evaluator musí zůstat nezávislé na WGPU, aby šly testovat přes
`cargo test`. Při přidání příkazu:

1. Přidejte reprezentaci/parsování v `src/timeline.rs`.
2. Rozhodněte, zda příkaz posouvá kreslicí kurzor a jak ovlivňuje seek.
3. Přidejte test minimálního programu a hraničního času.
4. Aktualizujte [DSL referenci](DSL_REFERENCE.md).

Při změně chování dokumentujte odlišně to, co parser akceptuje, a to, co
renderer skutečně zobrazuje.

## Projektový JSON

Soubor `wisp-project.json` obsahuje verzi, název, zdroj, seznam pravidel
materiálů, viditelnost vrstev a objekt kamery. Při přidání povinného pole je
nutné zajistit zpětnou kompatibilitu nebo výslovně zvýšit verzi schématu.
Nenačitatelný či neplatný soubor nesmí nahradit otevřený projekt.
