# Uživatelský návod

## Spuštění

V kořeni projektu spusťte:

```powershell
cargo run
```

Okno obsahuje paletu a programové tiles vlevo, WGPU 3D viewport uprostřed,
materiály a vrstvy vpravo a transport s časovou osou dole.

## Ukázkové projekty

- **Late Spark**: bod `origin`, tah `ribbon`, změna bodu v čase 0,5 s a
  pulzující materiál tahu od 1,5 s.
- **Neon Helix**: opakovaný program pro prostorovou spirálu s materiálem
  `pulse`.

Přepnutí ukázky načte celý program, vrátí scénický čas na začátek a zarovná
kameru na geometrii.

## Sestavení The Late Spark pomocí tiles

Po spuštění je Late Spark již načten. Pro vyzkoušení od prázdného programu
vyberte a smažte všechny jeho tiles, poté vkládejte příkazy z palety v tomto
pořadí:

1. **Layer ink**
2. **GOTO 0, 0, 8** — po výběru tile nastavte číselná pole X/Y/Z.
3. **Point cyan**
4. **Stroke ribbon ↓10 / 2 s** — vloží platnou skupinu Begin/Move/End atomicky.
   Vyberte prostřední tile pohybu a upravte vzdálenost nebo dobu.
5. **Offset -1.5 point**
6. **AT 1.5 ribbon pulse**
7. **Wait 3 s**

Výsledkem je stejný program i časové chování jako u ukázky. Tile se vloží za
vybranou tile; bez výběru se přidá na konec. Pole vzdálenosti a doby přijímají
libovolná konečná čísla včetně desetinných hodnot, například `13.75` a `2.25`.
Vložení celé skupiny tahu najednou zabrání nevalidnímu mezistavu s otevřeným
tahem.

## Tiles a zdroj

Tiles vycházejí z vnořeného AST, nikoli z čísel řádků. Zobrazují kategorii
(Move, Draw, Time, Layers), výběr tile označí odpovídající rozsah ve zdrojovém
editoru a příkazy uvnitř `REPEAT` mají vnořené cesty.

- Přesouvání: přetažením na jinou tile, tlačítky **Move ↑ / Move ↓** nebo
  klávesami **Alt+↑ / Alt+↓**.
- Mazání: tlačítkem **Delete** nebo klávesou **Delete**.
- Vkládání: klikněte na paletu; příkaz se vloží za vybranou tile, nebo na konec.
- Editace: vyberte tile pohybu nebo `GOTO` a upravte její číselná pole.
- Zdrojový editor podporuje celý DSL. Platná změna aktualizuje AST, časovou osu
  i náhled. Neplatný návrh ponechá poslední validní projekt, AST i náhled
  nedotčené a zobrazí diagnostiku. Použijte **Revert to last valid source**.

Tile mutace přepisuje zdroj kanonickým formátováním AST; komentáře ve zdroji
proto mohou být při takové mutaci odstraněny.

## Časová osa

- **Play / Pause** spustí nebo zastaví přehrávání.
- **Step** přejde na další odlišnou hranici, například začátek pohybu nebo
  časovou událost.
- **Reset** nastaví čas na nulu.
- **Instant** skočí na konec scény.
- **Follow End** při pozastavení přesune čas na konec po platné změně programu.
- Posuvník umožňuje ruční scrubbing a vypne Follow End.
- Ruler zobrazuje rozsahy pohybů a značky materiálových událostí. Kliknutí na
  značku zastaví přehrávání a nastaví čas přesně na čas dané události.

Souřadnice Wispa, počty viditelných bodů/tahů, FPS a informace o aktivním
pohybu jsou uvedeny pod časovou osou.

## 3D viewport a kamera

- Levé tažení v viewportu: orbit.
- Pravé tažení: posun pohledu.
- Kolečko: zoom.
- **Frame drawing**: vystředí a přiblíží body, tahy a rozsah pohybů.

Viewport vykresluje geometrii přes WGPU. Kamera je nezávislá na editaci zdroje;
mění se pouze při ručním ovládání, Frame drawing nebo načtení projektu.

## Materiály a vrstvy

Panel **Material rules** obsahuje pravidla materiálů `cyan`, `pink` a `pulse`.
Pravidla používají omezený typovaný jazyk s proměnnými `time`, `age`,
`stroke_u`, `position`, lokálními `let`, aritmetikou, `vec3`, `abs`, `fract`,
`smoothstep` a `mix`. Podporuje přiřazení `color` a `emission`. Výstup se
generuje jako WGSL a validuje přes Naga. Neplatná úprava ponechá poslední
validní materiál aktivní.

Pravidlo `pulse` obsahuje výraz:

```text
fract(stroke_u - time * 0.4)
```

Pro otočení směru světelného pásu změňte pouze znaménko: `time * -0.4`.

Panel **Layers** přepíná viditelnost jednotlivých vrstev. Skrytí vrstvy
nemění zdroj ani časovou osu.

## Uložení a načtení

**Save** a **Load** používají `wisp-project.json` v aktuálním pracovním
adresáři. Verze projektu 1 ukládá zdroj, materiálová pravidla, viditelnost
vrstev a nastavení kamery. Starší projekt bez kamery použije výchozí hodnoty;
neznámá verze nebo nevalidní obsah se odmítne bez nahrazení otevřeného projektu.

## Omezení

- Není k dispozici dialog pro výběr cesty; ukládá se do pevného souboru v
  pracovním adresáři.
- Paleta nabízí užitečné výchozí příkazy, ale ne všechny parametry všech
  příkazů lze upravit samostatným formulářem. Pro úplnou kontrolu použijte DSL.
- Jazyk materiálů je záměrně omezený, není to libovolný WGSL editor.
- Automatické testy nenahrazují ruční vizuální kontrolu v nativním okně.

Podporovaná syntaxe a limity jsou v [referenci DSL](DSL_REFERENCE.md).
Architekturu a přesný stav popisuje [přehled implementace](ARCHITEKTURA_A_STAV.md).
