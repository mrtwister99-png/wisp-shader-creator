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

## Sestavení The Late Spark bez psaní kódu

1. Klikněte na **Nový projekt**. Prázdný projekt obsahuje standardní materiály
   `cyan`, `pink` a `pulse`, čas scény 0 a zastavené přehrávání.
2. V **Paletě příkazů** klikněte na **Vrstva**. Vpravo ve **Vlastnosti karty**
   přepište název na `ink` a stiskněte Enter.
3. Zvolte **Přidat na konec** a klikněte na **Přesun na**. Ve Vlastnosti karty
   nastavte X = 0, Y = 0, Z = 8.
4. Klikněte na **Bod**. Výchozí název je `origin` a materiál `cyan`.
5. Klikněte na **Tah**. Výchozí název je `ribbon`, materiál `cyan`. Tah je
   skupina, která se v seznamu zobrazuje jako jedna karta s tlačítkem
   **+ Přidat pohyb**.
6. Vyberte kartu **Tah**, přepněte na **Přidat dovnitř** a klikněte na **Pohyb**.
   Ve Vlastnosti karty nastavte Směr = **Dolů**, Vzdálenost = 10, Doba (s) = 2.
7. Vyberte kartu **Tah**, přepněte na **Vložit za** a klikněte na **Událost**.
   Nastavte Kdy = **O … dříve**, O kolik dříve = 1,5, Cíl = **Bod**,
   Název = `origin`, Materiál = `pink`. Znaménko mínus se zadává samo.
8. Nechte novou událost vybranou a klikněte znovu na **Událost**. Nastavte
   Kdy = **V čase**, Čas (s) = 1,5, Cíl = **Tah**, Název = `ribbon`,
   Materiál = `pulse`.
9. Klikněte na **Čekat** a ve Vlastnosti karty nastavte Doba (s) = 3.

Výsledkem je stejný program i časové chování jako u ukázky. Číselná pole
přijímají desetinnou čárku i tečku (`1,5` i `1.5`); do zdrojového kódu se vždy
ukládá tečka. Vložení celé skupiny tahu najednou zabrání nevalidnímu mezistavu
s otevřeným tahem.

Ovládání vložení:

- **Vložit za** vloží kartu za vybranou kartu; u skupiny Tah až za její konec.
- **Přidat dovnitř** vloží kartu do skupiny **Tah** nebo **Opakovat**.
- **Přidat na konec** vloží kartu na konec programu i při vybrané kartě.

## Karty a zdroj

Karty vycházejí z vnořeného AST, nikoli z čísel řádků. Výběr karty označí
odpovídající rozsah ve **Zdrojovém kódu** a postavení kurzoru na platný příkaz
vybere odpovídající kartu. Příkazy uvnitř `REPEAT` a `BEGIN_STROKE` jsou
odsazené.

- Přesouvání: tlačítky **↑ / ↓**, klávesami **Alt+↑ / Alt+↓**; tah se přesouvá
  jako celá skupina.
- Mazání: tlačítkem **−** nebo klávesou **Delete**; smazáním tahu zmizí celá
  skupina.
- Editace: vyberte kartu a upravte pole ve **Vlastnosti karty**. Inspektor
  obsahuje formuláře pro Vrstvu, Přesun na, Bod, Tah, Pohyb, Otočení, Čekat,
  Opakovat a Událost včetně výběru cíle a materiálu.
- **Vrátit poslední platný kód** vrátí zdroj po neplatném ručním zásahu.

Neplatný ručně psaný kód zůstane editovatelným návrhem a poslední platný náhled
se nemění. Odmítnutá akce karty (například vložení dovnitř, když není vybraná
skupina) nechá platný program nedotčený a vypíše české vysvětlení vedle palety.

Tile mutace přepisuje zdroj kanonickým formátováním AST; komentáře ve zdroji
proto mohou být při takové mutaci odstraněny.

## Časová osa

- **Přehrát / Pozastavit** spustí nebo zastaví přehrávání; pauza zastaví i čas
  shaderu, takže materiály neběží dál.
- **Další krok** přejde na další odlišnou hranici, například začátek pohybu
  nebo časovou událost, včetně velmi krátkých intervalů.
- **Na začátek** nastaví čas scény na nulu.
- **Ukázat výsledek** jednorázově skočí na konec scény.
- **Sledovat konec** trvale drží čas na konci po platné změně programu.
- Posuvník **Kreslicí čas** umožňuje ruční scrubbing a vypne **Sledovat konec**.
- Pravítko zobrazuje rozsahy pohybů, značky materiálových událostí a playhead
  na stejném měřítku. Kliknutí na značku zastaví přehrávání a nastaví čas
  přesně na čas dané události, i uprostřed pohybu. Dvě události ve stejném čase
  zůstávají obě klikatelné.

Souřadnice Wispa, počet skutečně viditelných bodů a tahů (bez skrytých vrstev),
FPS a informace o aktivním pohybu jsou uvedeny pod časovou osou. Během
přehrávání je zvýrazněna karta právě prováděného pohybu.

## Rychlé ověření (0,50 s)

1. Spusťte `cargo run` a klikněte na **The Late Spark**.
2. Na časové ose klikněte na značku **0,50 s**.
3. Potvrďte, že se kolem bodu `origin` v Z = 8 zobrazí růžový vnější prstenec
   v barvě materiálu `pink`.

Tento krátký průchod ověří načtení ukázky, přesný seek na událost a barvu
materiálu v nativním okně.

Ve **Vlastnosti karty** se u události zobrazuje čas scény tak, jak ho spočítal
kompilátor, u opakované události počet spuštění a rozsah časů. U pohybu je
vidět rozsah času scény. U relativní události je vidět výpočet například
`2,00 s − 1,50 s = čas scény 0,50 s`.

## Psaní příkazy a Jsem Wispa

Dvě tlačítka nahoře ve viewportu otevírají klávesové autorství:

- **Psaní příkazy** zapne klávesy v běžném orbitovém pohledu.
- **Jsem Wispa** vstoupí do první osoby, pozastaví přehrávání a postaví Wispa
  na konec programu včetně orientace. Tlačítko **Zpět do editoru** (nebo Esc
  v klidu) obnoví předchozí orbitovou kameru i stav přepínače Psaní příkazy.

Klávesy se zachytávají jen tehdy, když je aktivní viewport a žádné textové pole
nemá fokus. Ve zdrojovém kódu, v přejmenování, v inspektoru ani v dialogu se
písmena, číslice, Tab, mezerník ani šipky nezachytávají. Mimo autorství zůstává
Tab normální navigací fokusu a Ctrl/Cmd zkratky se nemění.

Nová karta se vždy zapisuje na konec programu, dovnitř otevřeného tahu nebo
dovnitř právě zaznamenávaného vzoru. Vybraná karta ani playhead časové osy
vkládací místo nemění; aktuální cíl ukazuje popisek **Zápis:**.

| Klávesa | Akce | Co se vloží |
|---|---|---|
| A / D | Otočit doleva / doprava | `YAW 15` / `YAW -15` |
| ↑ / ↓ | Naklonit nahoru / dolů | `PITCH 15` / `PITCH -15` |
| W | Letět dopředu | krátký stisk `FORWARD 1 OVER 1`, držení plynulý let |
| O / L | Stoupat / klesat | `UP 1 OVER 1` / `DOWN 1 OVER 1`, vždy podle světové Z |
| T | Přesun na souřadnice | dialog X/Y/Z s `GOTO`; uvnitř tahu se odmítne s vysvětlením |
| Mezerník | Začít / ukončit tah | celá dvojice `BEGIN_STROKE … END_STROKE` |
| Tab | Položit bod | `POINT` s jedinečným názvem a zvoleným materiálem |
| X | Čekat | `WAIT` s výchozí dobou 1 s |
| V | Vrstva | `LAYER` s existujícím nebo novým názvem |
| R | Zaznamenat opakování | první stisk začne vzor, druhý otevře počet opakování |
| M | Materiál v čase | formulář v režimu `V čase` → `AT` |
| M, 1 | Materiál dříve | formulář v režimu `O … dříve`, kladná doba → záporný `OFFSET` |
| M, 2 | Materiál později | formulář v režimu `O … později`, kladná doba → kladný `OFFSET` |
| Esc | Zrušit | nejdřív dialog nebo vzor, z letu zpět do editoru |

M a 1 nebo 2 nejsou současný akord: M otevře formulář hned a nabídne
`V čase · 1 Dříve · 2 Později`. Jakmile má fokus textové pole, číslice se píšou
normálně. Časová pole přijímají `1,5` i `1.5`; do zdroje se ukládá tečka.

### Let v první osobě

- Krátký stisk W, O nebo L (do 200 ms) vloží přesně jeden krok o jedné
  jednotce za jednu sekundu. Delší držení letí rychlostí 1 jednotka scény za
  sekundu a čas se měří od stisku, ne od konce prahu.
- Držení bez zatáčení se uloží jako jeden pohyb, například dvousekundové W
  vytvoří přibližně `FORWARD 2 OVER 2`, ne stovky karet.
- Při zatáčení se let vzorkuje po 0,1 s scénického času. Vzniklé krátké
  otočky a pohyby zachovají cestu před zatáčkou i po ní a celkovou dobu letu.
- První stisknutá překladová klávesa vlastní pohyb až do uvolnění; současné
  W+O tedy nepřidávají dvě překrývající se pohybové karty. Pravidlo je vidět
  i v nápovědě ve viewportu.
- Pravé tlačítko myši řídí samotného Wispa: tažení myši k sobě zvedá příď,
  tlačení od sebe ji sklápí, pohyb doleva/doprava zatáčí. Bez W se Wisp otáčí
  na místě, s W se zakřivuje skutečná dráha. Uvolnění tlačítka zachová poslední
  směr a let pokračuje dál. Šipky zůstávají neinvertované.
- Svislé natočení není nijak omezené, takže plná svislá smyčka je dosažitelná
  i vzhůru nohama. Kamera první osoby ukazuje malý kříž, stav kreslení a stav
  záznamu; vlastní neprůhledný marker Wispa se v první osobě nekreslí.

### Vzor a opakování

První R spustí transakční záznam vzoru. Zaznamenávají se pohyby, otočení,
řízení myší i výslovná čekání; přesun, vrstvy, body, přepínání tahu a
materiálové události jsou během záznamu odmítnuté s českým vysvětlením a vzor
zůstane zachovaný. Druhý R otevře **Počet opakování**. Zadané číslo je celkový
počet provedení: jeden předvedený průchod a číslo 12 znamená dvanáct průchodů,
ne třináct. Do programu se vloží jediný editovatelný blok `REPEAT`; první
průchod mimo něj nevzniká. Každý další průchod navazuje na polohu a orientaci
předchozího, protože příkazy jsou relativní. Začne-li záznam uvnitř tahu,
zůstane `REPEAT` uvnitř tohoto tahu a všechny průchody kreslí jednu stopu.
Esc z dialogu počtu se vrátí k záznamu; zrušení záznamu zahodí jen rozpracovaný
vzor a vrátí počáteční pózu.

### Krátký příklad

Mezerník zapne stopu → drž W a pravé tlačítko → táhni myš k sobě a vykresli
smyčku → pusť W → Mezerník ukončí stopu.

## 3D viewport a kamera

- Levé tažení v viewportu: orbit.
- Pravé tažení: posun pohledu.
- Kolečko: zoom.
- **Zobrazit celou kresbu**: vystředí a přiblíží body, tahy a rozsah pohybů.
- **Psaní příkazy** a **Jsem Wispa**: klávesové autorství a let v první osobě
  (viz předchozí sekce). V první osobě pravé tlačítko nepohybuje kamerou, ale
  řídí Wispa.

Viewport vykresluje geometrii přes WGPU. Kamera je nezávislá na editaci zdroje;
mění se pouze při ručním ovládání, Zobrazit celou kresbu nebo načtení projektu.
Kliknutí ani kolečko v pravém panelu kamerou nepohnou.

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
- Rozhraní je česky v paletě, vlastnostech karet, časové ose a chybových
  hlášeních. Panel **Materiály** používá jazyk materiálů a zůstává technický.
- Přejmenování bodu, tahu nebo vrstvy přepíše jednoznačné odkazy v událostech.
  Když je nový název obsazený, přejmenování se odmítne s vysvětlením. Dlaždice
  při vkládání samy nabízejí volný název.
- Jazyk materiálů je záměrně omezený, není to libovolný WGSL editor.
- Automatické testy nenahrazují ruční vizuální kontrolu v nativním okně.
  Nativní okno nebylo v tomto prostředí ručně ověřeno; nikdo zde také ručně
  neproletěl smyčku skutečnou myší a klávesnicí.
- Záznam vzoru neobsahuje přesun, změnu vrstvy, nový bod, přepnutí tahu ani
  materiálovou událost; tyto akce se během záznamu odmítnou.
  Nativní okno nebylo v tomto prostředí ručně ověřeno.

Podporovaná syntaxe a limity jsou v [referenci DSL](DSL_REFERENCE.md).
Architekturu a přesný stav popisuje [přehled implementace](ARCHITEKTURA_A_STAV.md).
