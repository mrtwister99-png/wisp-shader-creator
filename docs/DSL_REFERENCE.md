# Reference jazyka Wisp DSL

Parser je implementován v `src/dsl.rs` a vytváří vnořený AST včetně rozsahů
zdroje a diagnostik s řádkem a sloupcem. Kompilátor timeline zatím převádí
ověřený zdroj do modelu pohybů, objektů a materiálových událostí samostatně.
Ne všechny cílové vlastnosti editoru jsou už implementované; viz část
[omezení aktuálního parseru](#omezení-aktuálního-parseru).

## Komentáře a zápis

- Prázdné řádky se ignorují.
- `#` i `//` začínají komentář do konce řádku.
- Čísla se parsují jako konečná desetinná čísla typu `f32`.
- Doba pohybu a `WAIT` nesmí být záporné.
- Příkazy se oddělují novými řádky.
- Blok `REPEAT` začíná složenou závorkou na řádku s příkazem; uzavírací
  závorka stojí samostatně na řádku.

## Příkazy

| Příkaz | Příklad | Účinek |
|---|---|---|
| `LAYER name` | `LAYER ink` | Nastaví aktivní vrstvu pro další body a tahy. |
| `GOTO x y z` | `GOTO 0 0 8` | Okamžitě nastaví pozici během kompilace. Zakázáno uvnitř otevřeného tahu. |
| `POINT name MATERIAL material` | `POINT origin MATERIAL cyan` | Vytvoří bod na aktuální pozici. |
| `BEGIN_STROKE name MATERIAL material` | `BEGIN_STROKE ribbon MATERIAL cyan` | Začne nový tah na aktuální pozici. |
| `END_STROKE` | `END_STROKE` | Ukončí aktuální tah. |
| `FORWARD distance OVER seconds` | `FORWARD 2 OVER 1` | Pohyb podle směru natočení. |
| `UP distance OVER seconds` | `UP 2 OVER 1` | Pohyb ve světovém směru +Z. |
| `DOWN distance OVER seconds` | `DOWN 2 OVER 1` | Pohyb ve světovém směru -Z. |
| `YAW degrees` | `YAW 15` | Otočí směr kolem světové osy Z. |
| `PITCH degrees` | `PITCH 12` | Nakloní směr pohybu. |
| `WAIT seconds` | `WAIT 3` | Posune kreslicí kurzor bez pohybu. |
| `REPEAT count { ... }` | viz níže | Rozbalí tělo opakovaně při kompilaci. |
| `AT seconds SET KIND name MATERIAL material` | `AT 1.5 SET STROKE ribbon MATERIAL pulse` | Naplánuje událost na absolutní čas. |
| `OFFSET signed_seconds SET KIND name MATERIAL material` | `OFFSET -1.5 SET POINT origin MATERIAL pink` | Naplánuje událost relativně ke kreslicímu kurzoru. |

`KIND` je `POINT`, `STROKE` nebo `LAYER`. Závorku `{` pište na stejný řádek
jako `REPEAT`; uzavírací `}` patří na samostatný řádek.

## Časový model

Čas je v sekundách. Při průchodu příkazů kompilátor drží kreslicí kurzor:

- Pohyb `DOWN 10 OVER 2` naplánuje pohyb od času 0 do 2 a posune kurzor na 2.
- `WAIT 1` posune kurzor o jednu sekundu.
- `POINT`, `LAYER`, `YAW`, `PITCH` a definice události samy kurzor neposouvají.
- `AT 1.5 ...` určuje absolutní čas 1,5 s.
- `OFFSET -1.5 ...` po pohybu končícím v čase 2 s znamená čas události 0,5 s.
- Událost před časem nula nebo pro neexistující bod/tah způsobí chybu kompilace.
- Události se vyhodnocují v čase a při shodě času v pořadí rozbaleného zdroje.
- Konec scény je maximum konečného kreslicího času a nejpozdější události.

Ukázka:

```text
LAYER ink
GOTO 0 0 8
POINT origin MATERIAL cyan
BEGIN_STROKE ribbon MATERIAL cyan
DOWN 10 OVER 2
END_STROKE
OFFSET -1.5 SET POINT origin MATERIAL pink
AT 1.5 SET STROKE ribbon MATERIAL pulse
WAIT 3
```

Ukázka definuje scénu do času 5 s; událost bodu nastane v čase 0,5 s.
Při zpětném scrubbingu se materiálové události znovu vyhodnocují z počátku.

## Opakování a limity

- Počet opakování musí být od 1 do 10 000 a vnoření je omezeno na 64 úrovní.
- Rozbalený program včetně příkazů `REPEAT` je omezen na 100 000 příkazů.
- Součet vrcholů tahů a bodů je omezen na 250 000.
- Každý pohyb uvnitř tahu se vzorkuje přibližně po 0,05 s, nejvýše 400
  vzorků na jeden pohyb.

Limity rozbalení a geometrie parser vyhodnotí bez vytvoření rozbaleného AST.
Odhalení tahu je stále vzorkované, ne matematicky spojité. Diagnostiky parseru
uvádějí původní řádek a sloupec; chyby vzniklé až při vyhodnocení timeline mohou
stále odkazovat na rozbalené příkazy.

## Umístění objektů a vrstev

- Souřadnice jsou spojité `f32`; `UP` a `DOWN` používají osu Z světa.
- `FORWARD` používá aktuální směr.
- Objekty se vytvářejí v aktivní vrstvě.
- Jméno bodu se nesmí opakovat mezi body; jméno tahu se nesmí opakovat mezi
  tahy. Bod a tah mohou mít stejné jméno, protože se kontrolují odděleně.
- Otevřený tah nelze vnořit, `END_STROKE` vyžaduje otevřený tah a program
  nesmí skončit s otevřeným tahem.
- Pohyb mimo tah mění pozici Wispa, ale nepřidává vrcholy do tahu.

## Omezení aktuálního parseru

- Přesné časové přehrávání `GOTO` mezi pohyby není plně reprezentováno v
  evaluátoru. `GOTO` funguje jako výchozí pozice v ukázkových programech;
  scrubbing do mezer okolo pozdějšího `GOTO` nemusí ukázat správnou pozici.
- `GOTO` uvnitř otevřeného tahu, vnořené tahy a `END_STROKE` bez otevřeného tahu
  parser odmítne s diagnostikou na zdrojové pozici.
- Událost cílená na `LAYER` se aplikuje na všechny objekty této vrstvy
  přítomné v modelu při vyhodnocení; přesná pravidla „jen objekty již
  existující v okamžiku události“ nejsou kompletně vynucena.
- Jména materiálů nejsou kontrolována proti definovaným pravidlům.
- Výrazy materiálu zatím nejsou součástí tohoto DSL parseru ani vykreslovacího
  pipeline.
- Některé chyby jsou hlášeny jako text bez přesné pozice ve zdrojovém souboru.

Tato reference popisuje aktuální přijímanou syntaxi, nikoli garanci kompletního
chování cílové Phase 1.
