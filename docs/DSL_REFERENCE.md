# Reference jazyka Wisp DSL

Parser je implementován v `src/dsl.rs` a vytváří vnořený AST včetně rozsahů
zdroje a diagnostik s řádkem a sloupcem. Kompilátor timeline přijímá toto AST
a vytváří deterministický model pohybů, objektů, vrstev a materiálových událostí.
Materiálová pravidla jsou samostatný omezený jazyk; nejsou součástí syntaxe
příkazů v této části.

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
| `FLIGHT name AT seconds LAYER layer { … }` | viz níže | Pojmenovaný průlet s vlastním kurzorem, pózou a vrstvou. Jen na nejvyšší úrovni. |
| `POSE x y z HEADING x y z RIGHT x y z` | `POSE 0 0 1 HEADING 0 1 0 RIGHT 1 0 0` | Počáteční póza průletu; jediné povolené místo je první příkaz v `FLIGHT`. |

`KIND` je `POINT`, `STROKE` nebo `LAYER`. Závorku `{` pište na stejný řádek
jako `REPEAT`; uzavírací `}` patří na samostatný řádek.

## Časový model

Čas je v sekundách. Při průchodu příkazů kompilátor drží kreslicí kurzor:

- Pohyb `DOWN 10 OVER 2` naplánuje pohyb od času 0 do 2 a posune kurzor na 2.
- `WAIT 1` posune kurzor o jednu sekundu.
- `POINT`, `LAYER`, `YAW`, `PITCH` a definice události samy kurzor neposouvají.
- `AT 1.5 ...` určuje absolutní čas 1,5 s.
- `OFFSET -1.5 ...` po pohybu končícím v čase 2 s znamená čas události 0,5 s.
- Událost před časem nula nebo před vznikem cílového objektu či vrstvy způsobí
  chybu kompilace.
- Události se vyhodnocují v čase a při shodě času v pořadí rozbaleného zdroje.
- Objekt vytvořený ve stejném čase musí být ve zdroji **před** událostí, která
  ho mění. `POINT p MATERIAL cyan` následované `AT 0 SET POINT p MATERIAL pink`
  je platné; obrácené pořadí (`AT 0 …` před vytvořením bodu) skončí diagnostikou
  `event target … is created at the same time but after the event`.
- Kompilátor je jediná autorita času. UI ani dlaždice čas nepřepočítávají,
  pouze zobrazují resolved hodnoty z kompilátoru (skutečný čas události, počet
  a rozsah opakování, rozsah pohybu).
- Při události vrstvy se změní pouze objekty vrstvy, které už v jejím čase
  existovaly. Objekt vytvořený později si ponechá svůj původní materiál.
- `GOTO` změní pozici Wispa okamžitě v čase kreslicího kurzoru; seekování před
  a za příkazem proto vrací správnou pozici.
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

Příkaz `OFFSET -1.5 SET POINT origin MATERIAL pink` je kanonický zápis
relativní události; zdroj ukázky používá právě tento tvar a testy jej kompilují
přímo z `Project::late_spark()`.

## Průlety (`FLIGHT`)

Průlet je skupina pohybových příkazů s vlastním začátkem na společné časové
ose. Vrstva určuje, kam patří nové body a tahy; průlet určuje, kdy a odkud se
letí. V jedné vrstvě může být více průletů a v projektu může být průletů
libovolně mnoho (omezeno jen společnými limity).

```text
LAYER spirala
BEGIN_STROKE coil MATERIAL pulse
REPEAT 24 {
  FORWARD 0.25 OVER 0.1
  YAW 15
  PITCH 2
}
END_STROKE

FLIGHT jiskra AT 0.8 LAYER jiskry {
  POSE 0 0 1 HEADING 0 1 0 RIGHT 1 0 0
  BEGIN_STROKE spark MATERIAL cyan
  FORWARD 1 OVER 1
  END_STROKE
}
```

Pravidla:

- `FLIGHT` stojí na nejvyšší úrovni nebo přímo v bloku `EFFECT`: nesmí být
  v `REPEAT`, v otevřeném tahu ani v jiném průletu. Uvnitř průletu je `REPEAT`
  povolený a zůstává relativní k jeho kurzoru.
- Jméno průletu je jedinečné mezi průlety. Startovní čas musí být konečný a
  nezáporný.
- Tělo začíná příkazem `POSE`, který nese polohu i obě osy. `HEADING` je směr
  `FORWARD`, `RIGHT` je osa náklonu `PITCH`; díky tomu lze začít i vzhůru
  nohama. Nulové nebo rovnoběžné osy jsou diagnostika s řádkem a sloupcem.
- Tělo má vlastní kreslicí kurzor. V ukázce letí jiskra od 0,8 s do 1,8 s
  globálního času, zatímco spirála roste od 0 do 2,4 s.
- Konec průletu neposouvá kurzor ani pózu hlavního programu. Konec scény je
  maximum konce hlavního programu, všech průletů a všech událostí.
- `UP` a `DOWN` používají i uvnitř průletu světovou osu Z.
- `OFFSET` uvnitř průletu se počítá od kurzoru průletu převedeného na globální
  čas; `AT` zůstává materiálová událost, ne začátek pohybu. V průletu na
  nejvyšší úrovni je `AT` absolutní, v průletu uvnitř `EFFECT` je relativní
  k časové nule efektu.
- Při shodném globálním čase rozhoduje pořadí rozbaleného zdroje, tedy i pořadí
  průletu vůči hlavnímu programu.
- Limity expanze a geometrie platí pro celý projekt, nikoli pro každý průlet
  zvlášť.
- Pózu konkrétního průletu vydává kompilátor (`Timeline::flight_pose_at`),
  nezávisle na póze hlavního programu i na ostatních průletech.

## Efekty (`EFFECT` a `PLACE`)

Efekt je jedna definice z průletů a libovolný počet umístění. Definice stojí
na nejvyšší úrovni a obsahuje jen bloky `FLIGHT`; jejich časy jsou relativní
k časové nule efektu a jejich polohy k počátku umístění.

```text
EFFECT kouzlo {
  FLIGHT spirala AT 0 LAYER spirala {
    POSE 0 0 0 HEADING 0 1 0 RIGHT 1 0 0
    BEGIN_STROKE vlakno MATERIAL cyan
    REPEAT 24 {
      FORWARD 0.25 OVER 0.1
      YAW 15
      PITCH 2
    }
    END_STROKE
  }
  FLIGHT jiskra AT 0.8 LAYER jiskry {
    POSE 0 0 1 HEADING 0 1 0 RIGHT 1 0 0
    BEGIN_STROKE jiskra_tah MATERIAL pulse
    FORWARD 1 OVER 1
    END_STROKE
  }
}
PLACE kouzlo AT 0 POS 0 0 0 ROTATE 0
PLACE kouzlo AT 5.5 POS 5 0 1 ROTATE 90
```

Pravidla:

- `EFFECT` i `PLACE` stojí jen na nejvyšší úrovni; uvnitř efektu ani průletu
  nejsou povolené. `EFFECT` musí obsahovat aspoň jeden `FLIGHT` a nic jiného.
- Časová nula efektu je začátek jeho nejdřívějšího průletu. `FLIGHT … AT t`
  uvnitř efektu je `t` sekund po časové nule a `AT` uvnitř těla je také
  relativní k časové nule, takže každé umístění zachová stejné vzájemné
  zpoždění. `OFFSET` zůstává relativní ke kurzoru průletu.
- `PLACE effect AT čas POS x y z ROTATE stupně` je jedno umístění: světová
  poloha počátku efektu, čas začátku a otočení kolem světové osy Z. Světová
  poloha místa je `POS + Rz(ROTATE) * (místo v definici)`; osy `HEADING` a
  `RIGHT` se otáčejí stejně. Bez otočení a v `POS` rovném počátku definice
  vypadá umístění přesně jako původní sestava.
- Každé umístění je vlastní rozsah (`scope`): jeho body, tahy i materiálové
  události platí jen v něm. Událost v jedné kopii nemůže přebarvit objekt
  v jiné kopii a každá kopie má vlastní čas vzniku objektů, takže `age`
  začíná v každé kopii od nuly.
- Umístění se v programu objevují v pořadí zápisu; konec scény je maximum přes
  hlavní program, všechny průlety všech umístění a všechny události.
- Definice se nekopíruje: úprava průletu uvnitř `EFFECT` se projeví ve všech
  umístěních.

## Opakování a limity

- Počet opakování musí být od 1 do 10 000 a vnoření je omezeno na 64 úrovní.
- Rozbalený program včetně příkazů `REPEAT` je omezen na 100 000 příkazů.
- Odhadovaná geometrie bodů a tahů je omezena na 250 000 vrcholů.
- Při pohybu uvnitř tahu se ukládá jeho koncový bod a při vyhodnocení se
  dopočítá spojitý částečný segment přímo pro zvolený čas.

Odhad geometrie používá pro délku pohybu rozpočet 20 vzorků za sekundu,
omezený na 400 na příkaz. Částečný segment samotný se přesto vyhodnocuje
spojitě. Limity rozbalení a geometrie parser ověří ještě před kompilací.
Diagnostiky parseru i timeline uvádějí původní řádek a sloupec.

## Umístění objektů a vrstev

- Souřadnice jsou spojité `f32`; `UP` a `DOWN` používají osu Z světa.
- `FORWARD` používá aktuální směr.
- Objekty se vytvářejí v aktivní vrstvě.
- Jméno bodu se nesmí opakovat mezi body; jméno tahu se nesmí opakovat mezi
  tahy. Bod a tah mohou mít stejné jméno, protože se kontrolují odděleně.
- Otevřený tah nelze vnořit, `END_STROKE` vyžaduje otevřený tah a program
  nesmí skončit s otevřeným tahem.
- Pohyb mimo tah mění pozici Wispa, ale nepřidává vrcholy do tahu.

## Jazyk materiálových pravidel

Pravidla se upravují samostatně v inspektoru materiálů. Příklad pulzujícího
pravidla:

```text
let phase = fract(stroke_u - time * 0.4);
let distance = abs(phase - 0.5);
let band = 1.0 - smoothstep(0.02, 0.12, distance);
color = mix(vec3(0.03, 0.12, 0.22), vec3(1.0, 0.12, 0.72), band);
emission = 0.35 + 2.5 * band;
```

Podporuje číselné literály, lokální `let`, závorky, unární znaménka,
aritmetiku `+ - * /`, `vec3`, `abs`, `fract`, `smoothstep` a `mix`.
Vstupní proměnné jsou `time: f32`, `age: f32`, `stroke_u: f32` a
`position: vec3<f32>`. Každé pravidlo přiřadí `color` typu `vec3<f32>` a
`emission` typu `f32`. Vygenerovaný WGSL se validuje pomocí Naga; invalidní
pravidlo nenahradí poslední validní materiál.

Pravidlo `pulse` pohybuje pásem po délce tahu. Změna znaménka u `time * 0.4`
otočí směr postupu. Záměrně není dovoleno vkládat libovolný WGSL nebo
nepovolené funkce. Materiálový zdroj je omezen na 16 KiB, 4 096 tokenů,
256 statementů a hloubku výrazu 64.

## Omezení a oddělení jazyků

- `GOTO` uvnitř otevřeného tahu, vnořené tahy a `END_STROKE` bez otevřeného tahu
  parser odmítne s diagnostikou na zdrojové pozici.
- DSL parser nekontroluje, zda každý název materiálu z příkazu existuje v
  projektovém inspektoru; neznámý materiál není validní shader rule.
- Materiálová syntaxe je oddělená od DSL a má vlastní limity zdroje, tokenů,
  příkazů a hloubky výrazu.
- Panel **Materiály** vytváří jen názvy použitelné v DSL: začátek písmenem bez
  diakritiky nebo podtržítkem, pak písmena, číslice a podtržítko, nejvýš 32
  znaků a vždy jedinečně. Název z panelu se do příkazů zapisuje beze změny.
- Posun `AT` v bloku `FLIGHT` (v inspektoru nebo tažením na ose) mění jen
  začátek průletu: `OFFSET` uvnitř se posune s ním, absolutní `AT` zůstane.
  Změna, po které by událost nastala před vznikem cíle, se odmítne jako celek.
