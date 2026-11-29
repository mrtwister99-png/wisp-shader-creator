# Fáze a roadmapa

## Aktuální stav

Projekt dokončuje **Phase 1 – nativní editor Wisp**. Požadované jádro je
implementované: DSL a deterministická timeline, WGPU 3D viewport, validované
materiály, AST tiles, synchronizace zdroje, transport, vrstvy a projektový
JSON. Zbývá finální vizuální smoke test v reálném okně; sestavení a automatické
testy samy neprokazují všechny DPI/GPU a interakční scénáře.

## Stav implementačních kroků

| Krok | Stav | Ověřené schopnosti |
|---|---|---|
| **1. Nativní základ** | Hotovo | Winit 0.30, WGPU 0.20 a egui 0.28; nativní okno, egui UI a viewport surface. |
| **2. DSL parser** | Hotovo | AST, vnořené repeat, diagnostiky, limity, validace příkazů a zdrojové rozsahy. |
| **3. Timeline** | Hotovo | Deterministické kompilování, události, GOTO, zpětný seek, částečný tah a arc-length. |
| **4. WGPU viewport** | Implementováno | Grid, Wisp, body/tahy, kamera, pohybové zvýraznění a fit; vizuální ruční ověření zůstává samostatným krokem. |
| **5. Materiály** | Hotovo | Omezený parser/type checker, WGSL generování, Naga validace a zachování poslední validní pipeline. |
| **6. AST tiles** | Hotovo | Kategorizované vnořené tiles, numeric Move/GOTO fields, insert/move/delete a synchronizace s textem. |
| **7. Integrace** | Hotovo | Timeline ruler, pohybové rozsahy, event seek, vrstvy, Late Spark, Neon Helix, versioned JSON a dokumentace. |

## Známá omezení

- Vizuální a ruční interakční smoke test nebyl automatizovaně proveden; po
  změnách UI je třeba zkontrolovat nativní okno na cílovém počítači.
- Paleta používá předvolené hodnoty a formuláře neupravují všechna pole všech
  příkazů. Celý jazyk lze upravit v textovém editoru.
- Tile editace kanonicky formátuje AST a může odstranit komentáře.
- Save/Load používá pevný soubor `wisp-project.json`, nikoli file picker.
- Material rules jsou bezpečně omezený jazyk, nikoli libovolný WGSL editor.

## Kritérium Phase 1

Automatické acceptance testy pokrývají klíčové scénáře: Late Spark a Helix,
zpětné seekování a události, zlomkové pohyby, materiálový pulse, tile/source
round-trip, kameru a serializaci projektu. Phase 1 lze prohlásit za dokončenou
po úspěšném běhu `cargo fmt --all -- --check`, `cargo check`, `cargo test`,
spuštění `cargo run` a ručním ověření okna.
