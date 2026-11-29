# Fáze a roadmapa

## Aktuální fáze

Projekt je ve **Phase 1 – rozpracovaný desktopový prototyp**. Nejde o dokončenou
Phase 1 a žádná následující produktová fáze zatím nezačala. Současný základ
umožňuje spustit aplikaci, upravit část DSL, procházet ukázky a ovládat
časovou osu/kameru, ale důležité cílové části chybí.

## Stav podle původního implementačního pořadí

| Krok | Stav | Skutečný rozsah |
|---|---|---|
| **A. Nativní okno, WGPU, egui, světlé barvy** | Částečně | Winit okno, WGPU surface a egui UI fungují; WGPU zatím vykresluje UI a pozadí, nikoli vlastní 3D scénu. |
| **B. Parser a deterministická časová osa** | Částečně | Existuje parser, evaluator, opakování, události a několik testů. Nejsou ověřeny všechny požadované hraniční případy; zejména seek napříč `GOTO` není úplný. |
| **C. Viewport a správné zpětné seekování** | Částečně / prototyp | Body, vzorkované tahy, grid a Wisp se kreslí jako 2D projekce. Chybí skutečný 3D renderer, přesně spojité odhalení a plné časové zachování geometrie. |
| **D. Editovatelná pravidla materiálů** | Nehotovo | Pravidla se ukládají a mají základní textovou kontrolu, ale nejsou plně parsována, typována, validována Naga/WGSL ani použita v GPU materiálu. |
| **E. Tiles a synchronizace zdroje** | Částečně | Paleta, řádky zdroje, přetažení, klávesy a validní textové úpravy existují. Tiles nejsou editovatelná datová struktura; paleta přidává pevné příkazy na konec a chybí úplná obousměrná synchronizace/rozsahy. |
| **F. Vrstvy, timeline UI, Helix, ukládání a dokumentace** | Částečně | Obě ukázky, základní transport, přepínače vrstev a JSON projekt existují. Chybí značky událostí, plný materiálový efekt, některá přesná pravidla vrstev a vyspělé ovládání projektových souborů. |

## Největší rozdíly vůči cílové Phase 1

1. Implementovat skutečné 3D vykreslování geometrie a Wisp pohybu ve WGPU.
2. Nahradit textovou kontrolu materiálu omezeným parserem, type checkerem a
   skutečnou bezpečnou kompilací WGSL; zachovat poslední validní materiál při
   chybě.
3. Zpřesnit evaluator pro seek přes všechny okamžité akce, hlavně `GOTO`,
   vrstvy a objekty vznikající v různých časech.
4. Udělat AST/programový model kanonickým zdrojem pravdy pro editaci tiles i
   textu; přidat upravitelná pole, vkládání na pozici, vnořené repeat bloky a
   propojené zvýraznění.
5. Zlepšit timeline UI o ruler, rozsahy pohybů a klikatelné event značky.
6. Rozšířit automatické testy na zpětné seekování, stejné časové značky,
   arc-length, scoping vrstev, limity, round-trip zdroje/tiles a stav play vs
   instant.
7. Provést skutečnou vizuální kontrolu v desktopovém okně; úspěšný `cargo run`
   sám o sobě ověřuje pouze spuštění procesu.

## Kritérium dokončení Phase 1

Phase 1 lze označit za hotovou teprve tehdy, když klíčové scénáře z původního
zadání fungují end-to-end: skládání programu tiles, synchronizace zdroje,
správný časový náhled při dopředném i zpětném scrubbingu, editovatelný WGSL
materiál aplikovaný podél tahu, použitelný viewport a lokální round-trip
projektu. Současný stav tato kritéria nesplňuje.
