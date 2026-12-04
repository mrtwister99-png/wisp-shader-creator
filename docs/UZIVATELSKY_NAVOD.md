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
- **Kouzlo · spirála a jiskra**: dvě průlety spojené do efektu `kouzlo` a
  vložené dvakrát. Druhá kopie stojí jinde, je otočená o 90° kolem osy Z a
  začíná až po konci první scény (5,5 s).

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
- Playhead (svislá čára se šipkou) lze uchytit myší a tažením ho posunout
  dopředu i zpět. Tažení zastaví přehrávání a vypne **Sledovat konec**; čas se
  počítá přímo z polohy kurzoru na pravítku.
- Každý průlet má vlastní řádek **Průlet · jméno** se svým rozsahem. Kliknutí
  vybere průlet: otevře jeho kartu v programu i **Vlastnosti karty**; Ctrl+klik
  (nebo Shift+klik) přidá další průlet do výběru pro efekt. Pouhý výběr nemění
  čas, kameru ani dokument. Vodorovné tažení řádku posune začátek průletu;
  během tažení řádek ukazuje `původní → navržený` čas, puštění změnu potvrdí a
  Esc ji zruší. Tažení nikdy neposouvá playhead a začátek nesmí být záporný.
- Konec obsahu a rozsah zobrazený na pravítku jsou dvě různé věci. Pravítko
  vždy ukazuje kus místa za posledním příkazem a je označené `konec X s`.
  Když při tažení dojedete k pravému okraji, rozsah se plynule roztáhne, takže
  průlet lze přetáhnout i za dosavadní konec scény. Náhled zůstává pod kurzorem
  a playhead se přitom nehne. Puštění potvrdí nový začátek, konec scény se
  prodlouží až za nový konec průletu a **Zpět** vrátí původní začátek i původní
  konec scény.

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
- Levé tlačítko myši jen rozhlíží: tažení mění pohled dopředu/do stran, ale
  směr, orientaci ani dráhu Wispa neovlivní. Po uvolnění tlačítka se pohled
  vrátí před Wispa.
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

### Průlet od zvoleného času

Průlet je jeden blok `FLIGHT`: skupina pohybů, které začnou ve zvoleném čase
na společné časové ose. Vrstva a průlet jsou oddělené: výběr vrstvy jen určí,
do které vrstvy patří nové body a tahy, zatímco průlet určí čas a místo startu.

1. Postavte playhead (nebo posuvník) na čas, kdy má průlet začít.
2. Postavte se s Wispem tam, odkud se má letět — tlačítkem **Jsem Wispa**,
   klávesou T (přesun) nebo prostě letem nad spirálu.
3. Klikněte na **Nahrát průlet od tohoto času**. Panel ukáže jméno průletu,
   vrstvu, počáteční čas a místo startu. Vrstvu lze přepsat nebo vybrat;
   změna vrstvy nemění čas, polohu, orientaci ani kameru.
4. Tlačítko **Spustit záznam** spustí společně čas scény i záznam. Teprve
   tehdy běží čas: původní scéna se přehrává (spirála roste) a vy letíte novou
   Wispu. Než začnete kreslit, můžete se rozhlédnout; tato prodleva se uloží
   jako `WAIT`, protože je součástí výkonu. Čas v přípravě, v pauze ani
   v otevřeném dialogu se nezapisuje.
5. Během záznamu panel ukazuje **Nahrává se: vrstva · globální čas · tah**.
   Mezerník zapíná a vypíná tah, W/O/L letí, A/D a šipky otáčí, pravé tlačítko
   řídí Wispa a levé jen rozhlíží.
6. **Dokončit průlet** vloží jeden platný blok `FLIGHT` na konec programu;
   pokud je otevřený tah, bezpečně ho uzavře. **Zahodit průlet** vrátí stav před
   nahráváním a zdroj nezmění. Když blok nejde sestavit, panel to oznámí jako
   chybu, ne jako uložení. Klávesa R zůstává záznamem vzoru `REPEAT` a během
   průletu se odmítne.

Během záznamu se v první osobě nevyhodnocuje konec scény: vidíte přesně ty
části všech vrstev, které v daném globálním čase už vznikly, takže budoucí
spirála není vidět hotová.

Po **Dokončit průlet** se editor vrátí do orbitového pohledu s původní kamerou,
takže novou kartu můžete hned vybrat a upravit, aniž by další stisk W zapsal
další příkaz.

Hotový průlet je v programu jedna rozbalitelná karta **Průlet · jméno**
s editovatelnými příkazy včetně `POSE`, `REPEAT` i `WAIT` uvnitř těla. Karta
odpovídá jednomu příkazu v DSL a každý příkaz se ve stromu objeví právě jednou.
V inspektoru lze změnit **Začátek (s)** a vrstvu: posune se jen tento průlet,
jeho počáteční póza ani tvar dráhy se nemění. Relativní `OFFSET` uvnitř průletu
se posune s ním, absolutní `AT` zůstane na původním čase. Pokud by posun způsobil,
že by událost nastala dřív, než vznikne její cíl, změna se odmítne s českým
vysvětlením a zůstane poslední platná scéna.

Stejnou operaci jako pole **Začátek (s)** dělá i tažení řádku průletu na časové
ose. Dokončení průletu, potvrzené tažení i potvrzená úprava materiálu jsou vždy
jeden krok historie.

### Krátký příklad

Mezerník zapne stopu → drž W a pravé tlačítko → táhni myš k sobě a vykresli
smyčku → pusť W → Mezerník ukončí stopu.

Spirála a jiskra: vykreslete spirálu, přejeďte playheadem doprostřed jejího
růstu, klikněte na **Nahrát průlet od tohoto času**, spusťte záznam, chvíli
počkejte a proleťte kolem právě rostoucí špičky. Po dokončení přehrajte scénu
znovu — jiskra startuje ve zvoleném čase, zatáčí tam, kde jste zatáčeli, a
spirála zůstala beze změny.

## 3D viewport a kamera

- Levé tažení v viewportu: orbit.
- Pravé tažení: posun pohledu.
- Kolečko: zoom v jemných krocích pro přesné přiblížení.
- **Zobrazit celou kresbu**: vystředí a přiblíží body, tahy a rozsah pohybů.
- **Psaní příkazy** a **Jsem Wispa**: klávesové autorství a let v první osobě
  (viz předchozí sekce). V první osobě pravé tlačítko nepohybuje kamerou, ale
  řídí Wispa; levé tlačítko kamerou rozhlíží bez vlivu na Wispa.

Viewport vykresluje geometrii přes WGPU. Kamera je nezávislá na editaci zdroje;
mění se pouze při ručním ovládání, Zobrazit celou kresbu nebo načtení projektu.
Kliknutí ani kolečko v pravém panelu kamerou nepohnou.

## Materiály

Panel **Materiály** obsahuje pravidla materiálů `cyan`, `pink` a `pulse`.
Pravidla používají omezený typovaný jazyk s proměnnými `time`, `age`,
`stroke_u`, `position`, lokálními `let`, aritmetikou, `vec3`, `abs`, `fract`,
`smoothstep` a `mix`. Podporuje přiřazení `color` a `emission`. Výstup se
generuje jako WGSL a validuje přes Naga.

Pravidlo `pulse` obsahuje výraz:

```text
fract(stroke_u - time * 0.4)
```

Pro otočení směru světelného pásu změňte pouze znaménko: `time * -0.4`.

### Vlastní materiál

- **Nový materiál** otevře pole **Název nového materiálu** a tlačítko
  **Vytvořit**. Název musí být neprázdný, jedinečný a použitelný v DSL: začíná
  písmenem bez diakritiky nebo podtržítkem, pokračuje písmeny, číslicemi nebo
  podtržítkem (nejvýš 32 znaků). Nový materiál začne jednoduchým platným
  pravidlem.
- **Vytvořit kopii** u každého materiálu vytvoří `jméno_kopie` (nebo `_2`, `_3`)
  s přesným zdrojem originálu.
- Nový materiál se hned nabízí u tahu, bodu i materiálové události. Vytvoření
  ani výběr materiálu sám nic nepřebarví — mění se jen ten příkaz, kterému
  materiál přiřadíte.
- Rozepsaný text je **návrh**, ne uložené pravidlo. Dokud ho nepotvrdíte
  tlačítkem **Použít** nebo neopustíte pole, projekt používá poslední funkční
  pravidlo a materiál se vykresluje postaru. **Vrátit** obnoví potvrzený text.
  Neplatný výraz se zobrazí s diagnostikou, nenahradí funkční pravidlo, nezmění
  projekt a neoznačí ho jako uložený.
- **Ukázka: chladnouci_jiskra** přidá hotový příklad: čerstvě nakreslená část
  je světlá a teplá, starší postupně chladne do modré. Přechod vychází z `age`,
  tedy ze stáří místa, ne z globálního `time`; když průlet posunete na pozdější
  čas, nově vzniklá špička začíná znovu světlá.

## Efekty

Efekt je jedna pojmenovaná definice z několika průletů a libovolný počet jejích
umístění. Co jednou zaletíte, použijete znovu jinde a v jiném čase, aniž byste
sestavu kopírovali příkaz po příkazu.

Panel **Efekty** vpravo pracuje s výběrem průletů na časové ose:

- Klikněte na řádek průletu, Ctrl+kliknutím přidejte další. Panel ukáže
  **Vybrané průlety**.
- Do pole **Název** napište jméno efektu (písmena bez diakritiky, číslice a
  podtržítko, nesmí začínat číslicí ani být příkaz jazyka).
- **Počátek** X, Y, Z je bod, od kterého je definice měřená. Výchozí hodnota je
  startovní pozice prvního vybraného průletu, takže sestava zůstane přesně tam,
  kde byla.
- **Vytvořit efekt z výběru** je jeden krok historie. Vznikne blok `EFFECT` a
  první umístění `PLACE` se stejným počátkem a časem, takže se scéna nezmění a
  sestava se nevykreslí dvakrát. Časovou nulou efektu je začátek nejdřívějšího
  vybraného průletu; průlety si mezi sebou zachovají zpoždění.

U každého efektu je seznam jeho umístění:

- **Vložit umístění** přidá další kopii definice jako samostatný krok historie.
  Nové umístění začíná kus za koncem scény a má stejnou pozici jako první.
- Pole **začátek**, **pozice** X, Y, Z a **otočení Z (°)** mění jen toto jedno
  umístění. Otočení je kolem světové osy Z kolem počátku umístění. Rychlost
  přehrávání ani měřítko se v této verzi nemění.
- **Odebrat** smaže jen toto umístění, definice zůstane a ostatní kopie se
  nezmění.
- Úprava samotné definice (třeba příkaz uvnitř průletu v programu) platí pro
  všechna umístění, protože existuje jen jedna definice.

Každá kopie má vlastní objekty a vlastní čas vzniku: materiál založený na `age`
začíná v každé kopii stejně „čerstvý“ a materiálová událost v jedné kopii
nemůže přebarvit bod ani tah v druhé.

Vytvoření efektu se odmítne s českým vysvětlením, když by vznikla skrytá
závislost: když vybraný průlet mění objekt, který vznikl mimo výběr, nebo když
okolní program odkazuje na objekt z vybraného průletu. Hláška řekne, který
přesně odkaz překáží. Efekty se v této verzi nevnořují.

Definice i umístění jsou součástí zdrojového programu, takže je ukládá a načítá
stejný soubor jako zbytek projektu. Starší projekty bez efektů se otevírají
beze změny.

## Vrstvy

Panel **Vrstvy** přepíná viditelnost jednotlivých vrstev. Skrytí vrstvy
nemění zdroj ani časovou osu.

## Historie a vracení změn

Tlačítka **Zpět** a **Znovu** v horní liště (zkratky Ctrl+Z a Ctrl+Shift+Z,
resp. Ctrl+Y) procházejí potvrzené editace dokumentu. Historie je společná pro
zdroj i materiály a sahá nejvýš 80 kroků.

- Jeden krok je dokončený průlet, potvrzené tažení průletu, potvrzená úprava
  materiálu, vytvoření či kopie materiálu, vytvoření efektu, vložení umístění,
  jeho posun nebo odebrání a také úprava karty. Souvislé psaní do jednoho pole
  je jeden krok, ne jeden krok na stisk klávesy.
- Do historie nepatří snímky živého náhledu, pohyb kamery, posun playheadu ani
  nepotvrzený návrh.
- V rozepsaném textovém poli zůstává běžné textové undo. Když má pole fokus,
  Ctrl+Z vrací text v něm, ne dokument.
- Vrácení změny nikdy nepohne kamerou ani playheadem; pouze znovu sestaví scénu.

## Uložení, otevření a varianty

Horní lišta má **Nový projekt**, **Otevřít…**, **Uložit** a **Uložit jako…**.
Název aktivního souboru je vidět vpravo v liště (do prvního uložení
**Neuložený soubor**).

- **Uložit** zapisuje do aktivního souboru. Dosud neuložený projekt otevře
  dialog **Uložit jako…**, kde zvolíte cestu i název.
- **Uložit jako…** uloží kopii pod novým jménem; původní soubor zůstane beze
  změny. Tím vznikne varianta, kterou můžete otevřít samostatně.
- **Otevřít…** načte jiný projekt. Celý soubor se nejdřív zvaliduje (verze,
  kamera, materiály, sestavení zdroje) a teprve potom nahradí otevřenou scénu;
  poškozený soubor tedy nic nezničí. Dosavadní `wisp-project.json` se otevírá
  stejně jako každý jiný projekt.
- Zavření dialogu je zrušení, ne chyba: nic se nezmění a aktivní cesta zůstane
  původní. Aktivní cesta se mění až po úspěšném uložení nebo otevření.
- Když je v projektu neuložená práce, **Nový projekt**, **Otevřít…**, načtení
  ukázky i zavření okna nejdřív nabídnou **Uložit / Zahodit / Zrušit**. Když
  ukládání selže nebo výběr cesty zrušíte, původní akce se neprovede. Neuložený
  návrh materiálu ani rozpracovaný průlet se nikdy nezahodí potichu.
- Zápis jde přes dočasný soubor, který se po úspěšném zápisu přejmenuje na cíl.
  Když zápis selže, poslední funkční soubor zůstane a projekt se neoznačí jako
  uložený.

Verze projektu 1 ukládá zdroj, materiálová pravidla, viditelnost vrstev a
nastavení kamery. Starší projekt bez kamery použije výchozí hodnoty; neznámá
verze nebo nevalidní obsah se odmítne bez nahrazení otevřeného projektu.

## Omezení

- Jazyk materiálů zůstává technický (anglické výrazy), zbytek rozhraní je
  česky.
- Historie sleduje dokument, ne kameru: krok zpět nevrátí pohled ve viewportu.
- Efekt v této verzi nemění rychlost přehrávání ani měřítko, jen začátek,
  pozici a otočení kolem světové osy Z. Efekty se nedají vnořit do sebe a nedají
  se sdílet mezi projekty.
- Přejmenování bodu, tahu nebo vrstvy přepíše jednoznačné odkazy v událostech.
  Když je nový název obsazený, přejmenování se odmítne s vysvětlením. Dlaždice
  při vkládání samy nabízejí volný název.
- Jazyk materiálů je záměrně omezený, není to libovolný WGSL editor.
- Záznam vzoru neobsahuje přesun, změnu vrstvy, nový bod, přepnutí tahu ani
  materiálovou událost; tyto akce se během záznamu odmítnou.
- Průlet nelze vnořit do jiného průletu, do `REPEAT` ani do otevřeného tahu.
- Automatické testy nenahrazují ruční vizuální kontrolu v nativním okně.
  Nativní okno se v tomto prostředí otevřelo, ale scénář „Spirála a jiskra“
  zde nikdo neproletěl skutečnou myší a klávesnicí.

Podporovaná syntaxe a limity jsou v [referenci DSL](DSL_REFERENCE.md).
Architekturu a přesný stav popisuje [přehled implementace](ARCHITEKTURA_A_STAV.md).
