# Fáze a roadmapa

## Aktuální stav

Projekt má hotovou **Phase 1 – nativní editor Wisp**, **Fázi 2 – Wisp 1.1**
i navazující autorskou **Fázi 3 – Wisp 1.2**. The Late Spark lze sestavit
výhradně z dlaždic bez psaní DSL, rozhraní je české a inspektor pokrývá všechny
příkazy jazyka. Poslední ověření
proběhlo úspěšně: `cargo fmt --all -- --check`, `cargo check --locked` a
`cargo test --locked` (160 testů, 0 selhalo). `cargo run` otevřel nativní okno a
běžel 12 s bez chyby v logu.

Ruční myší průchod nativním oknem nebyl v tomto prostředí proveden. Nativní
okno nebylo ručně ověřeno. Automatické testy a úspěšné sestavení neprokazují
všechny DPI, GPU a interakční scénáře.

## Fáze 1 – nativní editor

| Krok | Stav | Ověřené schopnosti |
|---|---|---|
| **1. Nativní základ** | Hotovo | Winit 0.30, WGPU 0.20 a egui 0.28; nativní okno, egui UI a viewport surface. |
| **2. DSL parser** | Hotovo | AST, vnořené repeat, diagnostiky, limity, validace příkazů a zdrojové rozsahy. |
| **3. Timeline** | Hotovo | Deterministické kompilování, události, GOTO, zpětný seek, částečný tah a arc-length. |
| **4. WGPU viewport** | Hotovo | Grid, Wisp, body/tahy, kamera, pohybové zvýraznění a fit; vizuální ruční ověření zůstává samostatným krokem. |
| **5. Materiály** | Hotovo | Omezený parser/type checker, WGSL generování, Naga validace a zachování poslední validní pipeline. |
| **6. AST tiles** | Hotovo | Kategorizované vnořené tiles, numeric Move/GOTO fields, insert/move/delete a synchronizace s textem. |
| **7. Integrace** | Hotovo | Timeline ruler, pohybové rozsahy, event seek, vrstvy, Late Spark, Neon Helix, versioned JSON a dokumentace. |

## Fáze 2 – Wisp 1.1 (hotovo)

| Oblast | Stav | Co je hotové |
|---|---|---|
| **Prázdný projekt** | Hotovo | `Nový projekt` vytvoří prázdný program se standardními materiály; neuložené změny vyžadují potvrzení. |
| **Dlaždice bez kódu** | Hotovo | Typovaná paleta `Paleta příkazů`, jednoznačné názvy, vkládání `Vložit za` / `Přidat dovnitř` / `Přidat na konec`, přesun `↑/↓` a `Alt+↑/↓`, mazání `−` a `Delete`. |
| **Skupiny** | Hotovo | Tah a `Opakovat` se chovají jako atomická skupina; smazání nebo přesun tahu vezme celý `BEGIN_STROKE … END_STROKE`; vložení za skupinu míří až za `END_STROKE`. |
| **Inspektor** | Hotovo | Formuláře pro Vrstvu, Přesun na, Bod, Tah, Pohyb, Otočení, Čekat, Opakovat a Událost včetně cíle, materiálu a režimu `V čase` / `O … dříve`. |
| **Čeština** | Hotovo | Všechny nové uživatelské texty česky, přeložené i zbytky angličtiny v upravených panelech; čísla s desetinnou čárkou, do DSL/JSON s tečkou; společná pravidla v `src/text.rs`. |
| **Pořadí v čase** | Hotovo | Kompilátor je jediná autorita času: `order`/`span`, vytvoření objektu ve stejném čase musí předcházet události v pořadí rozbaleného zdroje, jinak diagnostika. |
| **Resolved časy** | Hotovo | Inspektor zobrazuje skutečný čas události, u opakované události počet spuštění a rozsah, u relativní události výpočet; `timings_for_span`, `movement_for_span` a `event_times_for_span` jsou veřejné. |
| **Transport** | Hotovo | `Další krok` bez epsilonu, `Instant` a `Sledovat konec` jsou odlišné režimy, pauza zmrazí i čas shaderu, `Na začátek` a `Ukázat výsledek` doplňují ovládání. |
| **Vizuál** | Hotovo | Pozadí `#dedede`, burgundy `#5c0000`, sky blue `#58bbf5`; vnější prstenec bodu v barvě materiálu (0,34 vs wisp 0,29); počet viditelných bodů a tahů nezahrnuje skryté vrstvy. |
| **Dokumentace** | Hotovo | Pravidlo českých textů ve `VYVOJ_A_TESTY.md`, walkthrough od `Nový projekt` v `README.md` a `UZIVATELSKY_NAVOD.md`. |

## Fáze 3 – Wisp 1.2 (hotovo)

| Oblast | Stav | Co je hotové |
|---|---|---|
| **Psaní příkazy** | Hotovo | Přepínač zapne klávesy jen v aktivním viewportu; mimo něj zůstává Tab, psaní i Ctrl/Cmd beze změny. Cíl zápisu ukazuje `Zápis: konec programu` nebo `Zápis: uvnitř tahu …`. |
| **Klávesy** | Hotovo | A/D `YAW ±15`, ↑/↓ `PITCH ±15`, W/O/L pohyb, T `GOTO`, mezerník tah, Tab bod, X `WAIT`, V vrstva, R vzor, M materiál v čase; M,1 a M,2 jsou sekvence. |
| **Tah** | Hotovo | Mezerník vkládá celou dvojici `BEGIN_STROKE`/`END_STROKE`, bod zůstává samostatný objekt a nikdy nezačíná tah. |
| **První osoba** | Hotovo | `Jsem Wispa` pozastaví přehrávání, použije koncovou pózu z kompilátoru, ukáže kříž a stav a `Zpět do editoru` obnoví orbitovou kameru i přepínač. |
| **Let** | Hotovo | Stisk do 200 ms vloží předvolbu, držení letí 1 jednotku za sekundu od stisku; přímé držení se sloučí do jednoho pohybu, zatáčení se vzorkuje po 0,1 s. První překladová klávesa vlastní pohyb. |
| **Řízení myší** | Hotovo | Pravé tlačítko řídí Wispa s invertovaným svislým vstupem, bez W otáčí na místě, s W zakřivuje dráhu, po uvolnění pokračuje posledním směrem; plná svislá smyčka je bez clampu. Levé tlačítko rozhlíží kameru a směr Wispa nemění. Relativní vstup, grab a uvolnění při Esc, ztrátě fokusu i opuštění režimu. |
| **Vzor** | Hotovo | R zaznamená transakční vzor, druhé R otevře celkový počet provedení, vloží se jeden `REPEAT`, průchody navazují relativně a zůstávají uvnitř tahu; zrušení vrátí počáteční pózu. |
| **Ověření** | Hotovo | Deterministické testy s řízeným časem: bod versus tah, struktura vzoru, směr a uvolnění, plná smyčka a replay, různé snímkové frekvence, navazování průchodů, časy materiálů a bezpečnost vstupu. |

## Fáze 3b – přesný záznam a souběžné průlety

| Oblast | Stav | Co je hotové |
|---|---|---|
| **Věrnost záznamu** | Hotovo | `Gesture` vzorkuje po 0,1 s absolutní mřížce a otočku zapisuje až do okna, ve kterém vznikla; regresní test „rovně → zatáčka → rovně“ ověřuje pózu před, v a po zatáčce i při jiném rozložení snímků. Rovný let roste v náhledu už při držení, po uvolnění zůstane jeden příkaz. |
| **Okrajové případy** | Hotovo | Rozhlížení před W se nezmění na uletěnou vzdálenost, krátký stisk během R posune pózu přesně o jeden uložený krok, klávesová otočka během letu hned mění směr a ztráta fokusu nejdřív zruší gesto a vrátí pózu na jeho začátek. |
| **DSL `FLIGHT`** | Hotovo | Pojmenovaný blok s `AT`, `LAYER` a povinným `POSE` (poloha + `HEADING` + `RIGHT`); vlastní kurzor i póza, `REPEAT` relativní, `OFFSET` od kurzoru průletu, `AT` absolutní, konec scény maximum všech průletů; diagnostiky pro nulové/rovnoběžné osy, vnoření, duplicity a záporný start. |
| **Workflow** | Hotovo | Playhead + vrstva + `Nahrát průlet od tohoto času`, `Spustit záznam` spustí společný čas, čekání se uloží jako `WAIT`, dokončení vloží jeden editovatelný blok, zahození nechá zdroj beze změny a chyba kompilace se neoznámí jako uložení. |
| **Editor a osa** | Hotovo | Karta `Průlet · jméno` s dětmi, inspektor mění jen začátek a vrstvu daného průletu, pojmenovaný řádek na časové ose. |

## Fáze 3c – od nahraného průletu k hotovému projektu

| Oblast | Stav | Co je hotové |
|---|---|---|
| **Ovládání a fokus** | Hotovo | Během záznamu průletu klávesnice patří průletu: fokus textového pole se zruší, takže W letí a nezačne psát do zdroje. Po **Dokončit průlet** se editor vrátí do orbitového pohledu, takže novou kartu lze hned vybrat bez zápisu dalšího příkazu. |
| **Střih průletu** | Hotovo | Kliknutí na řádek `Průlet · jméno` vybere kartu i vlastnosti, tažení řádku posune začátek stejnou operací jako pole v inspektoru, Esc tažení zruší a playhead se nehne. Začátek nesmí být záporný; posun, po kterém by událost předstihla vznik cíle, se odmítne s českým vysvětlením. |
| **Historie** | Hotovo | Jedna společná historie potvrzených editací (dokončený průlet, tažení, potvrzený materiál, vytvoření/kopie materiálu, úprava karty) s **Zpět**/**Znovu** a Ctrl+Z / Ctrl+Shift+Z. Psaní v jednom poli je jeden krok; náhled, kamera a playhead do historie nepatří. |
| **Vlastní materiál** | Hotovo | **Nový materiál** a **Vytvořit kopii** s validovaným jedinečným názvem, nový materiál je hned v nabídkách a sám nic nepřebarví. Návrh je oddělený od potvrzeného pravidla (`Použít`/`Vrátit`), neplatný výraz se hlásí s diagnostikou a poslední funkční pravidlo zůstane. Příklad `chladnouci_jiskra` chladne podle `age`. |
| **Soubory** | Hotovo | **Uložit**, **Uložit jako…** a **Otevřít…** s nativním dialogem, aktivní cesta až po úspěchu, potvrzení neuložené práce (Uložit / Zahodit / Zrušit) před Novým projektem, Otevřením, ukázkou i zavřením okna, validace celého souboru před nahrazením scény a zápis přes dočasný soubor. |

## Fáze 3d – posun za konec scény a znovupoužitelný efekt

| Oblast | Stav | Co je hotové |
|---|---|---|
| **Fokus dialoga** | Hotovo | Během záznamu průletu klávesnice patří průletu (W letí, fokus pole se zruší), ale otevřený dialog dostane klávesnici zpět, takže název i číslo jdou napsat. Obě pravidla určuje jedna metoda `flight_owns_keyboard`. |
| **Rozsah osy** | Hotovo | Konec obsahu je oddělený od rozsahu pravítka. Pravítko má vždy místo za posledním obsahem, při tažení u pravého okraje se plynule roztáhne a náhled zůstává pod kurzorem. Průlet jde přetáhnout za dosavadní konec; puštění scénu prodlouží, Esc nic nezmění a **Zpět** vrátí začátek i konec scény. Test simuluje celou posloupnost stisk → pohyb přes okraj → puštění / Esc. |
| **Definice efektu** | Hotovo | `EFFECT` na nejvyšší úrovni obsahuje jen průlety; časová nula je začátek nejdřívějšího z nich a polohy jsou relativní k počátku. `PLACE` přidá umístění se začátkem, pozicí a otočením kolem světové osy Z. |
| **Vytvoření z výběru** | Hotovo | Panel **Efekty** s výběrem průletů (Ctrl+klik), názvem a počátkem; výchozí počátek je pozice prvního vybraného průletu. Vytvoření nezmění scénu, sestava se nevykreslí dvakrát a je to jeden krok historie. |
| **Izolace kopií** | Hotovo | Každé umístění má vlastní `scope`: body, tahy i materiálové události platí jen v něm, objekty mají vlastní čas vzniku (`age` začíná od nuly) a vzájemné zpoždění průletů zůstává. |
| **Skryté závislosti** | Hotovo | Vytvoření se odmítne, když průlet odkazuje na objekt mimo výběr nebo okolní program odkazuje dovnitř výběru; hláška je česká a jmenuje překážející odkaz. |
| **Uložení a historie** | Hotovo | Definice i umístění jsou součástí zdrojového programu, takže přežijí uložení a načtení bez dat editoru; starší projekty se otevírají beze změny. Vytvoření, vložení umístění a jeho posun jsou samostatné kroky **Zpět**/**Znovu**. |

## Kritérium dokončení

Fázi 2 lze považovat za dokončenou při splnění všech bodů:

1. The Late Spark vznikne pouze z dlaždic a výsledný program odpovídá ukázce.
2. `cargo fmt --all -- --check`, `cargo check --locked` a `cargo test --locked`
   projdou; aktuálně 178 testů, 0 selhalo.
3. Inspektor zobrazuje resolved časy a odmítne neplatné názvy i neplatné akce
   dlaždic bez ztráty posledního platného programu.
4. Ruční ověření v nativním okně na cílovém počítači (myš, klávesnice, DPI).
   včetně skutečného letu smyčky. Tento bod zatím není splněn.

## Známá omezení

- Ruční vizuální a interakční smoke test nebyl automatizovaně proveden; po
  změnách UI je třeba zkontrolovat nativní okno na cílovém počítači.
- Historie sleduje dokument, ne kameru ani playhead.
- Tile editace kanonicky formátuje AST a může odstranit komentáře.
- Materiálová pravidla jsou bezpečně omezený jazyk, nikoli libovolný WGSL
  editor.
- Efekt v této verzi nemění rychlost ani měřítko, nevnořuje se a nesdílí se
  mezi projekty.
- Přesouvání dlaždic je řešeno tlačítky a klávesovými zkratkami, ne
  drag-and-dropem.
