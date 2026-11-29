# Wisp Shader Creator

Nativní desktopový prototyp vizuálního editoru kreslicího kurzoru Wisp. Projekt
je napsaný v Rustu a používá Winit, WGPU a egui.

> **Stav: Phase 1 je rozpracovaná, ne dokončená.** Aplikace už má nativní
> okno, editor zdrojového DSL, základní časovou osu, ukázkové programy a
> ovládání kamery. Náhled je zatím 2D projekce vykreslená přes egui, nikoli
> hotový 3D/WGSL renderer. Výrazy materiálů se do obrazu zatím nepromítají.
> Podrobnosti: [stav fází](docs/FAZE_A_ROADMAP.md).

## Spuštění

Po instalaci Rust toolchainu spusťte v kořeni projektu:

```powershell
cargo run
```

## Co prototyp umí

- Otevřít ukázky **The Late Spark** a **Neon Helix**.
- Upravit podporovaný DSL v textovém editoru; platný text přepočítá náhled.
- Vkládat několik přednastavených příkazů z palety.
- Vybrat příkazový řádek, přesouvat jej přetažením nebo klávesami **Alt+↑/↓**
  a smazat jej klávesou **Delete**. K dispozici jsou také tlačítka.
- Přetahovat příkazy na jiný příkaz; burgundská čára ukazuje místo vložení.
- Použít Play, Pause, Step, Reset, Instant, Follow End a posuvník času.
- Skrýt/zobrazit vrstvy, otáčet a posouvat pohled, měnit zoom a použít
  **Frame drawing**.
- Uložit a načíst lokální projekt JSON včetně nastavení kamery.

Přesné ovládání a omezení jsou v [uživatelském návodu](docs/UZIVATELSKY_NAVOD.md).

## Příklady a DSL

Programy The Late Spark a Neon Helix jsou uloženy jako výchozí editovatelné
zdroje v aplikaci. Syntaxe, časové chování a aktuálně podporované příkazy jsou
popsány v [referenci DSL](docs/DSL_REFERENCE.md).

**Pozor:** paleta zatím vkládá přednastavené příkazy na konec programu. Neumí
editovat jejich parametry v samostatných polích a nepokrývá celý DSL. Pro změnu
hodnot použijte textový editor.

## Dokumentace

- [Uživatelský návod](docs/UZIVATELSKY_NAVOD.md) — ovládání, editace, časová
  osa, projekty a současná omezení.
- [Reference DSL](docs/DSL_REFERENCE.md) — gramatika, příkazy, časový model a
  limity parseru.
- [Architektura a stav](docs/ARCHITEKTURA_A_STAV.md) — moduly, tok dat a
  rozdíly mezi prototypem a cílovým návrhem.
- [Fáze a roadmapa](docs/FAZE_A_ROADMAP.md) — kde se projekt nachází vůči
  plánovaným krokům.
- [Vývoj a testy](docs/VYVOJ_A_TESTY.md) — závislosti, příkazy a testovací
  pokrytí.

## Ověření

```powershell
cargo fmt --check
cargo check
cargo test
```

Testy ověřují část časové osy, parsování ukázek, několik časových stavů,
základní práci se zdrojovými řádky a round-trip dat kamery. Neověřují vizuálně
chování okna ani kompletní cílové požadavky Phase 1.
