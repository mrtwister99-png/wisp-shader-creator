# Architektura a stav implementace

## Tok dat

```text
Text v editoru nebo kliknutí na paletu
        ↓
src/timeline.rs: compile(source)
        ↓
Timeline (pohyby, body, tahy, události, hranice)
        ↓
evaluate(timeline, scene_time)
        ↓
egui painter: projekce gridu, tahů, bodů a Wispa
```

Při platné úpravě se uloží nový zdroj a nová časová osa. Při chybě parseru
zůstává poslední platná časová osa zachována a text je zobrazen jako návrh.

## Moduly

### `src/main.rs`

- Vytvoří Winit okno, WGPU surface a egui renderer.
- Zpracuje základní myš, kolečko, klávesy a modifikátory.
- Udržuje stav projektu, výběr tile, čas a kameru.
- Vykreslí editor, ovládací prvky a 2D projekci obsahu.
- Uloží a načte `wisp-project.json`.

### `src/program.rs`

Definuje serializovatelný `Project`, nastavení kamery, viditelnost vrstev,
výchozí programy a čisté operace přesunu/smazání zdrojového řádku.

### `src/timeline.rs`

Parser a evaluator nezávislý na GPU. Rozbalí `REPEAT`, vytvoří model pohybů a
geometrie, seřadí události a vytvoří stav pro zadaný scénický čas. Tahy jsou
vzorkovány do bodů; Wisp se během zaznamenaného pohybu interpoluje.

### `src/viewport.rs`

Obsahuje výpočet středu a poloměru hranic pro **Frame drawing**.

### `src/material.rs`

Obsahuje výchozí textová pravidla a základní textovou kontrolu návrhu WGSL.
Tato funkce není plnohodnotný parser ani validátor WGSL a její výstup není
připojen ke shaderu vykreslování.

### `shaders/viewport.wgsl`

Obsahuje samostatný fragment shader s barvou pozadí. V současném běhu se tento
shader nepoužívá k vykreslování geometrie; WGPU surface se čistí šedou barvou a
egui kreslí obsah přes vlastní renderer.

## Co je skutečně vykreslováno

Náhled používá egui painter pro grid, linky tahů, body a Wispa. Souřadnice se
otáčejí a promítají do 2D plochy. Nejsou zde 3D mesh objekty, hloubkový buffer,
perspektivní projekce, halo/glow shader ani aktivní WGSL materiály.

Názvy materiálů jsou v painteru převedeny na pevně dané barvy. Editace textu
pravidla proto zatím neovlivní vzhled. Samostatný soubor shaderu je v repozitáři,
ale není součástí pipeline.

## Stav obousměrné editace

- Platný textový zdroj aktualizuje časovou osu.
- Kliknutí palety připojí hardcoded řádek na konec zdroje.
- Tiles jsou v současnosti řádky zdroje, nikoli samostatný AST se zadanými
  poli a rozsahy zdrojového kódu.
- Přetažení, klávesové přesunutí a smazání přepisují řádek zdroje, poté se
  pokusí kompilovat. Neplatný návrh nepřepíše poslední platný náhled.
- Výběr tile a výběr textového příkazu nejsou propojeny.

## Uložení projektu

Soubor je JSON s verzí schématu, názvem, zdrojem, pravidly materiálů,
viditelností vrstev a nastavením kamery. Pole kamery má výchozí hodnotu pro
starší soubory bez tohoto pole. Ukládání používá pevný relativní název
`wisp-project.json`; v současnosti není dialog pro výběr cesty.

## Bezpečné předpoklady

Dokumentace a další vývoj by měly rozlišovat:

1. **Parser přijme syntaxi** — to ještě neznamená, že každé chování při
   scrubbingu odpovídá cílové specifikaci.
2. **Pravidlo lze uložit** — to ještě neznamená, že se zkompilovalo do WGSL
   nebo vykresluje.
3. **Aplikace používá WGPU surface** — to ještě neznamená, že obsah scény
   vykresluje vlastní 3D pipeline.

Detailní seznam chybějících částí je v [roadmapě](FAZE_A_ROADMAP.md).
