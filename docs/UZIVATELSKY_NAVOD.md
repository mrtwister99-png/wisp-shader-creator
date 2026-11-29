# Uživatelský návod

## Spuštění aplikace

V kořeni projektu spusťte:

```powershell
cargo run
```

Po spuštění se otevře nativní okno. Pracovní prostor obsahuje paletu a
programové řádky vlevo, náhled uprostřed, inspektor vpravo a ovládání času dole.

## Ukázkové projekty

- **Late Spark** načte program s bodem `origin`, tahem `ribbon` a změnami
  materiálu v čase.
- **Neon Helix** načte opakovaný program pro prostorovou spirálu.

Přepnutím ukázky se její zdroj zkompiluje, čas se nastaví na začátek a kamera
se znovu zarovná na geometrii.

## Paleta, řádky programu a zdroj

Kliknutí na tlačítko palety připojí jeho přednastavený příkaz na konec
programu. Paleta neotevírá formulář k editaci parametrů. Některé příkazy DSL,
například `GOTO`, `YAW`, `PITCH` a `REPEAT`, přidáte napsáním do zdroje.

Řádky pod nadpisem **PROGRAM TILES** jsou zatím zobrazením neprázdných řádků
zdroje, nikoli samostatným stromem příkazů. Výběr zvýrazní řádek v seznamu;
nepřenáší kurzor ani zvýraznění do textového editoru.

Úprava platného zdroje aktualizuje model časové osy a náhled. Při neplatném
zdroji aplikace zobrazí chybu a zachová poslední platnou časovou osu. Použijte
**Revert to last valid source**, pokud chcete vrátit text k poslední platné
verzi; dokud je text neplatný, příkazy z palety ani úpravy tiles se neprovedou.

### Přesouvání a mazání řádků

1. Kliknutím vyberte řádek příkazu.
2. Přesuňte jej přetažením na jiný řádek. Burgundská linka ukazuje stranu
   cílového řádku, kam se příkaz zařadí.
3. Alternativně použijte **Move ↑**, **Move ↓** nebo **Delete**.
4. Klávesové zkratky jsou **Alt+↑**, **Alt+↓** a **Delete**.

Při psaní ve zdrojovém editoru jsou tyto zkratky vypnuté. Přesun nebo smazání,
které vytvoří neplatný DSL, se ponechá jako návrh zdroje; poslední platný
náhled se tím nepřepíše. V takovém případě použijte návrat k platnému zdroji.

## Časová osa

- **Play / Pause** spustí a zastaví přehrávání.
- **Step** posune čas na další známou hranici časové osy.
- **Reset** nastaví čas na nulu; program nemaže.
- **Instant** nastaví čas na konec programu.
- **Follow End** při pozastavení přesune čas na konec po platné změně programu.
- Posuvník umožňuje ruční scrubbing; ruční změna vypne Follow End.

Zobrazené hodnoty obsahují scénický čas, souřadnice Wispa, počty bodů/tahů,
FPS a informaci, zda právě probíhá pohyb. Počty jsou orientační; v současném
prototypu mohou zahrnovat i body, které ještě nejsou viditelné.

Časová osa zatím nemá vykreslené značky událostí ani samostatný časový ruler.

## Kamera a náhled

- Levé tažení uvnitř náhledu otáčí projekcí.
- Pravé tažení posouvá pohled.
- Kolečko mění zoom.
- **Frame drawing** vystředí hranice bodů, tahů a pohybů a nastaví přiblížení.

Pohled je ortografická 2D projekce světových souřadnic vykreslovaná egui
painterem. Nejde zatím o plnohodnotnou 3D scénu s hloubkovým bufferem nebo
perspektivní kamerou.

## Vrstvy a materiály

V pravém panelu **Layers** lze přepínat viditelnost vrstev. Jde o zobrazení
objektů vrstvy; skrytí vrstvy nemaže zdroj.

V panelu **Material rules** lze upravovat text pravidel uložených v projektu.
Současná kontrola materiálu je pouze základní textová kontrola. Pravidla nejsou
kompilována do aktivního shaderu a změna pravidla se zatím neprojeví v náhledu.
Názvy `cyan`, `pink` a `pulse` jsou v náhledu vykresleny pevně přiřazenými
barvami; pulsující světlo zatím nefunguje.

## Uložení a načtení

Tlačítka **Save** a **Load** pracují se souborem `wisp-project.json` v
aktuálním pracovním adresáři. Soubor obsahuje zdroj, materiály, viditelnost
vrstev a nastavení kamery (úhel, zoom, cíl a posun). Načtení staršího JSON bez
kamery použije výchozí nastavení.

Chyba při čtení, parsování nebo ukládání se zobrazí v aplikaci. Neplatný soubor
nepřepíše otevřený projekt. Dialog pro výběr cesty ani více otevřených projektů
zatím nejsou implementované.

## Co prototyp zatím neumí

- Konfigurovat parametry každého tile samostatnými poli nebo udržovat
  obousměrnou synchronizaci AST ↔ tiles ↔ zdroj.
- Vykreslovat skutečnou 3D geometrii a dynamický glow/WGSL materiál.
- Zobrazit značky událostí a movement spans na ruleru.
- Zaručit přesné zpětné vyhodnocení všech `GOTO` příkazů.
- Poskytnout dokončený shader editor, validátor výrazů nebo plnou diagnostiku
  řádků a sloupců.

Podrobnější stav je uveden v [přehledu fází](FAZE_A_ROADMAP.md).
