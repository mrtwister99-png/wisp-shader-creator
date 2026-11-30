# Fáze a roadmapa

## Aktuální stav

Projekt má hotovou **Phase 1 – nativní editor Wisp**, **Fázi 2 – Wisp 1.1**
i navazující autorskou **Fázi 3 – Wisp 1.2**. The Late Spark lze sestavit
výhradně z dlaždic bez psaní DSL, rozhraní je české a inspektor pokrývá všechny
příkazy jazyka. Poslední ověření
proběhlo úspěšně: `cargo fmt --all -- --check`, `cargo check --locked` a
`cargo test --locked` (103 testů, 0 selhalo). `cargo run` otevřel nativní okno a
šel čistě zavřít.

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
| **Řízení myší** | Hotovo | Pravé tlačítko řídí Wispa s invertovaným svislým vstupem, bez W otáčí na místě, s W zakřivuje dráhu, po uvolnění pokračuje posledním směrem; plná svislá smyčka je bez clampu. Relativní vstup, grab a uvolnění při Esc, ztrátě fokusu i opuštění režimu. |
| **Vzor** | Hotovo | R zaznamená transakční vzor, druhé R otevře celkový počet provedení, vloží se jeden `REPEAT`, průchody navazují relativně a zůstávají uvnitř tahu; zrušení vrátí počáteční pózu. |
| **Ověření** | Hotovo | Deterministické testy s řízeným časem: bod versus tah, struktura vzoru, směr a uvolnění, plná smyčka a replay, různé snímkové frekvence, navazování průchodů, časy materiálů a bezpečnost vstupu. |

## Kritérium dokončení

Fázi 2 lze považovat za dokončenou při splnění všech bodů:

1. The Late Spark vznikne pouze z dlaždic a výsledný program odpovídá ukázce.
2. `cargo fmt --all -- --check`, `cargo check --locked` a `cargo test --locked`
   projdou; aktuálně 103 testů, 0 selhalo.
3. Inspektor zobrazuje resolved časy a odmítne neplatné názvy i neplatné akce
   dlaždic bez ztráty posledního platného programu.
4. Ruční ověření v nativním okně na cílovém počítači (myš, klávesnice, DPI).
   včetně skutečného letu smyčky. Tento bod zatím není splněn.

## Známá omezení

- Ruční vizuální a interakční smoke test nebyl automatizovaně proveden; po
  změnách UI je třeba zkontrolovat nativní okno na cílovém počítači.
- Save/Load používá pevný soubor `wisp-project.json`, nikoli file picker.
- Tile editace kanonicky formátuje AST a může odstranit komentáře.
- Materiálová pravidla jsou bezpečně omezený jazyk, nikoli libovolný WGSL
  editor.
- Přesouvání dlaždic je řešeno tlačítky a klávesovými zkratkami, ne
  drag-and-dropem.
