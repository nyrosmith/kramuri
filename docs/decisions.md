# Entscheidungen

Knappe Architektur- und Detailentscheidungen (Kontext · Entscheidung · Alternativen).

## D1 – Ein Crate im Repo-Root
- **Kontext:** Plan verlangt Workspace-Struktur; Fixtures liegen unter `tests/fixtures/`.
- **Entscheidung:** Cargo-Workspace mit genau einem Paket `kramuri` im Root (lib + bin). Frontend unter `web/`. Integrationstests nutzen die lib direkt.
- **Alternativen:** mehrere Crates (core/server/handlers) – verfrüht, mehr Build-Overhead.

## D2 – sqlx 0.8 mit gebündeltem SQLite
- **Kontext:** FTS5 + Trigram-Tokenizer (inkl. `remove_diacritics`, ab SQLite 3.45) müssen unabhängig von der System-SQLite verfügbar sein.
- **Entscheidung:** sqlx 0.8 (stabile, verbreitete API; 0.9 ist frisch mit geänderter Query-API). `libsqlite3-sys` 0.30 explizit mit Feature `bundled`. Queries ohne Compile-Zeit-Makros (`query_as` zur Laufzeit), damit kein `DATABASE_URL` zum Bauen nötig ist.
- **Alternativen:** rusqlite (kein async), sqlx 0.9.

## D3 – Frontend-Toolchain
- **Entscheidung:** Vite 8, TypeScript 5.9 (TS 7 ist der native Port; ESLint-Tooling noch nicht durchgehend kompatibel), Vitest, eigenes kleines i18n statt i18next (zwei Sprachen, flache Wörterbücher).

## D4 – Multi-Arch-Image per Cross-Compile
- **Kontext:** Rust unter QEMU zu bauen dauert für arm64 sehr lange.
- **Entscheidung:** `tonistiigi/xx` im Dockerfile, Rust wird auf der Build-Plattform für das Ziel kompiliert. Runtime `debian:bookworm-slim` + `fonts-dejavu-core` (Schrift für `<text>` in SVG-Vorschauen).
- **Alternativen:** musl/Alpine (kleiner, aber glibc-freie Builds von C-Abhängigkeiten fummeliger), distroless (keine Fonts ohne Umweg).

## D5 – Theme-Anwendung zur Laufzeit
- **Kontext:** Themes sind JSON, Wechsel ohne Reload, keine harten Werte im Komponenten-CSS.
- **Entscheidung:** Es gibt keine statische Token-CSS-Datei. Beim Start und bei jedem Wechsel erzeugt `applyTheme` ein `<style id="kramuri-theme">` mit allen Tokens auf `:root`. Vollständige Token-Map = Basis-Theme + Overrides. Eigenes CSS in separatem `<style>` danach.
- **Durchsetzung:** Stylelint `color-no-hex`, `color-named`, `function-disallowed-list` (rgb/hsl/…) sowie `stylelint-declaration-strict-value` für Farben, Abstände, Radien, Schatten, Schrift, z-index, Dauer.
- **Alternativen:** CSS-Datei pro Theme generieren (Build-Schritt, Benutzer-Themes bräuchten trotzdem Laufzeit-Pfad).

## D6 – Offline-Erkennung inkl. leerem Mountpoint
- **Kontext:** Ein nicht gemountetes NAS zeigt sich oft als *leerer*, aber existierender Ordner. Ohne Sonderbehandlung würden alle Dateien als fehlend markiert.
- **Entscheidung:** Eine Library ist offline, wenn der Wurzelpfad nicht lesbar ist **oder** leer ist, obwohl der Index vorhandene Dateien kennt. Konsequenz: Löscht der User wirklich *alle* Dateien einer Library, bleibt sie „offline“ statt Dateien als fehlend zu markieren – der sichere Fehlerfall.
- **Alternativen:** Marker-Datei im Library-Root (App darf in externe Libraries nicht schreiben), Mount-Erkennung über `/proc/mounts` (nicht portabel, im Container unzuverlässig).

## D7 – Gruppierung: Details
- Ordner-Override gilt für den Ordner **und** seine Unterordner (tiefster Override gewinnt). Innerhalb eines Ordners mit Strategie „Ordner“ bilden nur die direkten Dateien ein Design.
- Neue Datei: gehört zum Design einer Datei derselben Library mit gleichem `group_key` (automatisch zugeordnete bevorzugt), sonst neues Design.
- Zusammenführen markiert **alle** Dateien des Ergebnis-Designs als manuell; Aufteilen markiert die herausgelösten Dateien als manuell und kopiert die Tags ins neue Design (Tags beschreiben i. d. R. alle Teile).
- Strategie-Wechsel (Library oder Ordner) gruppiert nur automatisch zugeordnete Dateien neu. Bestehende Designs werden wiederverwendet (das Design mit den meisten Dateien einer Gruppe bleibt), neu entstehende Designs erben Metadaten (Tags, Beschreibung, Quelle, Lizenz, Favorit, Collections) ihres Ursprungs, geleerte Designs geben ihre Metadaten an die Empfänger ab. Automatisch vergebene Namen werden angepasst, vom User editierte (`name_manual`) nicht.
- Dateien, die durch geänderte Ignore-Muster herausfallen, werden wie verschwundene Dateien behandelt (`missing`, Frist) – ein versehentlich zu weites Muster kostet so keine Metadaten.
- Verschiebe-Erkennung: nur neue Dateien, deren Größe zu einer fehlenden Datei passt, werden sofort gehasht; alle anderen erst in der Hashing-Phase. Die Suche nach der fehlenden Datei läuft über alle Libraries.

## D8 – Hintergrundarbeit
- Ein Scan zur Zeit (Mutex), ein Worker-Loop mit Reihenfolge: Vorschauen sichtbarer Designs → Hashing (Batches à 16) → übrige Vorschauen. Hält I/O und RAM auf dem Pi niedrig.
- Watcher (`notify`) löst nach Debounce (Default 2 s) einen normalen, nur stat-basierten Rescan der betroffenen Library aus; zusätzlich periodischer Rescan (Default 1 h) und Rescan beim Start (setzt unterbrochene Initialisierungen fort).
- Initialisierungszustand ist vollständig aus der DB ableitbar (`init_phase`, `hash IS NULL`, `preview.status = 'pending'`), dadurch fortsetzbar ohne separates Job-Journal.

## D9 – Handler-Jobs im Kindprozess
- **Kontext:** Timeouts pro Job müssen die Queue wirklich freigeben. Ein laufendes resvg-Rendering lässt sich in einem Thread nicht abbrechen.
- **Entscheidung:** Jeder Job läuft als `kramuri __handle <typ> <datei> <ausgabe> <größe>` in einem Kindprozess (gleiches Binary), der bei Timeout gekillt wird. Nebeneffekte: Speicherspitzen beim Dekodieren bleiben nicht im Server-Heap, ein Absturz eines Handlers reißt den Server nicht mit. Der Kindprozess erzeugt auch das WebP. `job_subprocess = false` (In-Process) nur für Tests/Debugging.
- **Alternativen:** Thread + Abbruch-Flag (resvg bietet keines), WASM-Sandbox (später für Plugins).

## D10 – WebP-Kodierung über libwebp
- **Kontext:** `image` kann WebP nur verlustfrei schreiben (Fotos → mehrere 100 KB pro Vorschau).
- **Entscheidung:** Crate `webp` (gebündelte libwebp, BSD-3-Clause), verlustbehaftet, Qualität 82, max. 512 px Kante. Cross-Compile im Dockerfile übernimmt `xx` (C-Compiler fürs Ziel).
- **Alternativen:** verlustfreies WebP über `image` (reines Rust, aber ~10× größer), JPEG (Plan verlangt WebP, keine Transparenz).

## D11 – Vorschau-Status und Gründe
- `unsupported` mit Grund `no_handler` (kein Handler), `no_thumbnail` (FreeCAD/G-Code ohne eingebettetes Bild), `client` (STL/3MF: Browser rendert), `no_preview` (STEP). `failed` mit Fehlermeldung (Timeout, Größenlimit, kaputte Datei).
- Clientseitige Vorschauen werden nur für Typen angenommen, deren Handler `client_renderable` ist, und nie, wenn der Server bereits eine Vorschau erzeugt hat. Ein Reprocess behält eine vorhandene Client-Vorschau, solange der Server keine eigene liefert.
- Kategorien eines Designs = Kategorien seiner vorhandenen Dateien; hat es keine vorhandenen, die aller Dateien (sonst verschwände es aus der Kategorie-Navigation). Sortiert nach Wichtigkeit cad → vector → mesh → machine_code → image → document → other; die erste bestimmt das generische Icon.

## D12 – Visuelle Richtung
- **Kontext:** Werkzeug für Maker, Vorschauen sind der Inhalt.
- **Entscheidung:** Neutral-kühle „Werkstatt“-Palette mit Schneidematten-Grün als Akzent (statt Creme/Terrakotta, das generisch wirkt). Das eine markante Element: Vorschauen liegen auf einem feinen Schneidematten-Raster (zeigt zugleich Transparenz von SVG/PNG). Schrift IBM Plex Sans (OFL, lokal gebündelt über `@fontsource`, keine externen Requests). Kategorien als Farbpunkte, sonst zurückhaltende Chrome.
- **Konsequenz:** Suche/Facetten/Grid sind eine Seite (`Browse`), Favoriten und Collections sind dieselbe Seite mit festem Kontext (`base`-Parameter der API), damit alle Ansichten Suche, Filter und Kategorien haben.

## D13 – Such-Engine und Query-Modell vorgezogen
- **Kontext:** Die Übersicht (M5) braucht ein Listen-API; ein Provisorium hätte in M6 ersetzt werden müssen.
- **Entscheidung:** Query-Modell, Parser (nur serverseitig), Engine, Facetten und Tag-API sind mit M5 entstanden. Das Frontend formatiert nur (Struktur → Syntax, `web/src/query/format.ts`, gleiche Erwartungswerte wie der Rust-Test).
- Semantik: mehrere `kat:`/`typ:`/`lib:`/`col:` = ODER; `tag:a tag:b` = UND, `tag:a,b` = ODER, `-` = NICHT. `status:fehlend` = mindestens eine fehlende Datei. Duplikat = gleicher Hash in einem *anderen* Design.
- Facetten: Kategorie, Typ, Library, Collection disjunktiv (ohne den eigenen Filter gezählt), Tags und Status innerhalb der aktuellen Treffer.
- Ranking: Kombinierte Stufe mehrerer Suchwörter = schlechteste Stufe; innerhalb der Stufe BM25 (Name > Tags > Dateinamen > Beschreibung > Inhalt). „Meintest du“ erscheint bei < 3 exakten Treffern.
- Fuzzy-Wörterbuch enthält Wörter aus Design-Namen, Tags und Dateinamen (nicht aus Beschreibung/extrahiertem Text, wie im Plan).

## D14 – Upload und Import
- Ohne Ziel-Design: jede ZIP wird ein eigenes Design (Name = ZIP-Name), alle übrigen Dateien eines Uploads bilden **zusammen** ein neues Design (Name aus Formular oder Stamm der ersten Datei). Mit Ziel-Design werden alle Dateien (auch ZIPs, unverändert) hinzugefügt.
- Hochgeladene Dateien sind `manual` zugeordnet, damit sie bei Rescans nie wandern. Dateinamen vom Client werden auf den letzten Pfadteil reduziert und bereinigt.
- ZIP-Import: Einträge werden normalisiert, absolute Pfade/`..`/Laufwerke/Symlinks → Abbruch. Grenzen für Eintragszahl, deklarierte **und** tatsächlich entpackte Gesamtgröße sowie Kompressionsverhältnis pro Eintrag (Default 200:1). Entpackt wird in einen Staging-Ordner; nur bei Erfolg wird er zum Design-Ordner (alles oder nichts). `__MACOSX` und versteckte Dateien werden übersprungen.
- Design-ZIP enthält zusätzlich `kramuri-manifest.json` (spätere Import-Grundlage).
- Löschen: Dateien der Managed Library physisch (inkl. leerer Ordner). Ein Design kann nur gelöscht werden, wenn es keine *vorhandenen* Dateien in externen Libraries hat. Wird die letzte Datei eines Designs gelöscht, wird das Design mitgelöscht.

## D15 – Auth und CSRF
- Passwort: `KRAMURI_PASSWORD` (Env, dann in der UI nicht änderbar) oder in den Einstellungen gesetzt (argon2-Hash in `instance_setting`). Mindestens 8 Zeichen. Passwortwechsel beendet alle Sessions.
- Session: zufälliges 256-Bit-Token im Cookie `kramuri_session` (`HttpOnly`, `SameSite=Strict`), in der DB nur als blake3-Hash; Laufzeit konfigurierbar (Default 30 Tage). Kein `Secure`-Flag, da die App den TLS-Status hinter einem Reverse-Proxy nicht kennt (Doku empfiehlt HTTPS am Proxy).
- CSRF: Double-Submit – nicht-HttpOnly-Cookie `kramuri_csrf` + Header `X-CSRF-Token` bei allen ändernden Requests, auch ohne Passwort (schützt eine offene Instanz im LAN vor Fremdseiten).
- Öffentlich ohne Session: `GET /api/info`, `GET /api/session`, `POST /api/login` sowie die statische SPA. Fehlversuche beim Login werden um ~0,8 s verzögert.
- Benutzereinstellungen (Theme-Auswahl, eigenes CSS, Sprache) liegen serverseitig in `user_setting`; `localStorage` dient nur als Cache gegen Flackern beim Laden.

## D16 – Migrationen ab v0.1.0 eingefroren
- `migrations/0001_initial.sql` ist das Schema von v0.1.0 und darf nie mehr geändert werden (sqlx prüft zusätzlich Prüfsummen bereits angewendeter Migrationen). Änderungen nur als neue, vorwärtsgerichtete, nicht destruktive Migration.
- `tests/migrations/v0.1.0.db` + `.json` (erzeugt mit `cargo run --example gen_migration_db -- tests/migrations/v0.1.0`) enthält repräsentative Nutzerdaten; `tests/migrations.rs` migriert jede dort liegende DB und vergleicht den Snapshot (`src/snapshot.rs`). Pro Release eine neue DB ablegen, bestehende nie ändern. Ändert sich das Schema, muss `snapshot::take` angepasst werden, sodass es dieselben Daten liefert.

## D17 – FreeCAD-Exporte gehören zum Dokument
- **Kontext:** FreeCAD exportiert als `<Dokument>-<Body>.stl` (z. B. `StockBuddy-Body.stl` neben `StockBuddy.FCStd`); die Stamm-Regel trennte beide.
- **Entscheidung:** Bei Strategie „Stamm“ bekommt eine Datei `<name>-Body[Nummer].{stl,step,stp,3mf,obj}` den Gruppenschlüssel von `<name>`, wenn im selben Ordner `<name>.FCStd` liegt (Groß-/Kleinschreibung egal). Exakte Stamm-Treffer gruppieren wie bisher. Taucht das Dokument erst nach dem Export auf, wird die Library nach dem Scan neu gruppiert (nur automatische Zuordnungen, Metadaten wandern mit). Bestehende Libraries werden einmalig per Daten-Migration (`src/data_migrations.rs`) neu gruppiert.
- **Alternativen:** allgemeine Präfix-Regel `<name>-*` (fasst auch Unzusammengehöriges zusammen), keine Regel (Handarbeit).

## D18 – Ordnerpfad in der Suche (Nachtrag A)
- Eigene FTS5-Spalte `folders` (unicode61 und Trigram) statt Ordner im Dateinamen-Feld. Die FTS-Tabellen werden per Migration 0002 neu angelegt (abgeleitete Daten, keine Nutzerdaten) und beim nächsten Start aus den Haupttabellen neu aufgebaut (`instance_setting.search_rebuild`).
- Ranking: neue Stufe `folder` nach `exact`/`partial`/`fuzzy` für Designs, die **nur** über den Ordnerpfad passen; innerhalb der Stufe exakt vor Präfix/Teilwort vor Fuzzy.
- Verneinte Suchwörter (`-wort`) schließen nur über Name/Tags/Dateinamen/Inhalt aus; Ordner schließt man mit `-ordner:` aus.
- `ordner:` ist ein Präfix-Match auf ganze Segmente (`ordner:Weih` findet `Weihnachten` nicht), Vergleich nach Unicode-Normalisierung und Kleinschreibung – in Rust, da SQLites `lower()` nur ASCII faltet. Mehrere Werte = ODER, bibliotheksübergreifend.
- In der Managed Library ist der Ordner der Pfad innerhalb des Design-Ordners (ohne `<design-id>/`).
- Facette „Ordner“ zeigt die Ebene unter einem einzelnen gewählten Ordner, sonst die obersten Ordner (max. 50).

## D19 – Ordner-Tags (Nachtrag B)
- Pro Library `folder_tags` (Default aus) und `folder_tag_ignores` (normalisierte Namen, Defaults u. a. neu/new/downloads/export/temp/tmp/alt/old/archiv/archive/backup/misc/sonstiges). Reine Zahlen (auch mit `.`, `-`, `_`, z. B. `2024`, `1.2`) werden immer übersprungen; Namen mit `,` oder `"` (in Tags unzulässig) ebenfalls. Kandidaten sind alle Ordnersegmente des Pfads innerhalb der Library (Managed Library: ohne `<design-id>/`).
- `design_tag.source` = `manual` | `auto_folder`; Migration 0003 setzt bestehende auf `manual`. Manuelles Hinzufügen eines Auto-Tags macht ihn `manual`; beim Zusammenführen von Designs gewinnt `manual`.
- Tombstones (`design_tag_tombstone`, pro Design + Tag-Name) entstehen bei **jedem** manuellen Entfernen eines Tags sowie beim Umbenennen/Zusammenführen eines Tags, der auf einem Design automatisch war (der umbenannte Tag wird `manual`, der Ordnername kommt nicht zurück). Tombstones wandern beim Zusammenführen von Designs mit.
- `folder_tags::sync` berechnet die Auto-Tags betroffener Designs aus ihren aktuellen Dateien neu (nach Scan inkl. Verschiebungen, Merge/Split/Regroup, Einstellungsänderung); manuelle Tags bleiben unangetastet.
- „Alle Ordner-Tags entfernen“ löscht alle `auto_folder`-Zuordnungen der Designs dieser Library **und schaltet die Übernahme aus** – sonst kämen sie beim nächsten Scan zurück. Designs mit Dateien in weiteren Libraries behalten deren Ordner-Tags.
- Abgewählte Tags der Vorschau werden beim Übernehmen in die Ignore-Liste geschrieben.

## D20 – Umbenennen und Verschieben (Nachtrag C)
- **C1 Events:** Nur gepaarte Rename-Events (`Modify(Name(Both))`, bei inotify wenn beide Pfade im überwachten Baum liegen) werden direkt angewendet: alle Zeilen mit altem Pfad bzw. Präfix werden umgeschrieben (auch zwischen Libraries), ohne Hashing. Ungepaarte Hälften und Ziele in ignorierten Pfaden bleiben dem Rescan überlassen. Eine durch das Umbenennen überschriebene Datei verliert ihren Index-Eintrag. Anschließend folgt trotzdem der normale (billige) Rescan.
- **C1 Rescan:** Eine neue Datei wird nur sofort gehasht, wenn es eine fehlende Datei mit gleicher Größe **und** mtime gibt; bestätigt wird weiterhin nur bei genau einem Hash-Treffer. Dateien ohne Kandidaten hasht die normale Hashing-Phase. Folge: Wird eine Datei beim Kopieren mit neuer mtime verschoben, erkennt der Rescan das nicht automatisch – dafür gibt es die manuelle Neuzuordnung (C5, Vorschlag „gleicher Inhalt“).
- **C2:** Übertragen werden Gruppierungs-Overrides des Ordners und seiner Unterordner sowie Pfad-Ignore-Muster unterhalb des Ordners. Per Rescan gilt ein Ordner als umbenannt, wenn keine seiner früheren Dateien mehr am alten Ort liegt und alle unter genau einem neuen Ordner mit gleicher Struktur wiedergefunden wurden (nur für Ordner mit Override prüfbar; ignorierte Ordner haben keine indexierten Dateien, deren Muster wandern nur per Event). Sonst bleibt die Einstellung stehen und wird als „verwaist“ gemeldet (Override auf einen nicht existierenden Ordner), neu zuweisbar oder löschbar.
- **C3:** `design.name_is_auto`; `name_manual` bleibt aus Kompatibilität bestehen und wird synchron gehalten. Ein automatischer Name folgt nur, wenn er noch dem aus dem **alten** Pfad abgeleiteten Namen entspricht (so wandert der Name bei Designs aus mehreren Dateien nicht mit einer beliebigen Datei). Designs mit Namen aus dem Upload-Formular oder ZIP-Namen sind nicht automatisch. Bestehende Designs: Daten-Migration `name_is_auto` (Name nie bearbeitet und gleich dem von einer seiner Dateien abgeleiteten Namen).
- **C4:** Die Hash-Zuordnung sucht fehlende Dateien in allen Libraries. Offline-Quelle → Datei im Ziel ist neu; nach dem Wiederkommen schlägt C5 sie mit Grund „gleicher Inhalt“ vor.
- **C5:** Kandidaten = vorhandene Dateien, die seit dem Verschwinden (–60 s) indexiert wurden, plus alle mit gleichem Hash; mit Suchbegriff alle Pfade, die ihn enthalten. Punkte: Hash 100, Namensähnlichkeit (Levenshtein auf dem Stamm bzw. ≥ 4 gemeinsame Anfangszeichen) bis 40, gleicher Ordner 15 / benachbarter 8, gleicher Typ 10, Größenverhältnis bis 10, nach dem Verschwinden aufgetaucht 5; Top 20. Bestätigen: Die fehlende Zeile behält ihre ID (Titelbild-Verweis bleibt gültig) und übernimmt Ort und Inhaltsdaten der gewählten Datei, deren Zeile entfällt; Vorschau wird neu erzeugt; Zuordnung `manual`. War das bisherige Design der gewählten Datei danach leer, werden Tags (inkl. Herkunft), Favoriten, Collections und Tombstones übernommen und es wird gelöscht.

## D21 – Ordnerauswahl statt Pfad tippen
- `GET /api/fs/dirs?path=` listet nur Unterordner (keine Dateien) eines Server-Pfads, markiert bestehende Library-Wurzeln und das Datenverzeichnis, mit Schnellzugriffen (`/libraries`, `~`, `/mnt`, `/media`, `/srv`, `/data`, `/` – soweit vorhanden). Symlinks auf Ordner werden angezeigt. Versteckte Ordner nur auf Wunsch, max. 2000 Einträge.
- Hinter der normalen Authentifizierung. Ohne Passwort kann damit jeder im Netzwerk die Ordnerstruktur des Servers sehen – vertretbar, da er ohnehin alle indexierten Dateien sieht; im Container ist nur das Container-Dateisystem sichtbar.
- „Library hinzufügen“ beginnt mit der Ordnerauswahl, danach das Formular (Name aus dem Ordnernamen vorbelegt); der Pfad bleibt editierbar, „Durchsuchen …“ öffnet die Auswahl erneut.

## D22 – Eigene Vorschaubilder
- Fotos sind normale Dateien des Designs in der Managed Library (wie jeder Upload), keine eigene Bild-Verwaltung: sie erscheinen in Dateiliste, ZIP und Manifest, sind löschbar und ranken als Kategorie `image` ohnehin zuerst.
- Upload-Feld `as_cover=true` setzt das erste hochgeladene Bild als manuelles Titelbild (auch wenn schon eines gewählt war); angezeigt wird es, sobald seine Vorschau fertig ist. UI: Kachel „Foto hinzufügen“ in der Vorschau-Leiste und Drag & Drop auf die große Vorschau; nur PNG/JPEG/WebP.
- Alternativen: getrennte Design-Bilder (eigene Tabelle, nicht im Export), Vorschau pro Datei ersetzen – verworfen.

## D23 – LightBurn- und DXF-Handler
- LightBurn: nach der echten Datei aus M11 implementiert (siehe `docs/format-verification.md`); `.lbrn` best effort mit demselben Parser.
- DXF: Im Plan war eine DXF-Vorschau „bewusst nicht im MVP“. Nachdem eine echte DXF bereitgestellt wurde, ist sie ergänzt: eigener, kleiner ASCII-DXF-Parser (keine zusätzliche Bibliothek), Geometrie → SVG → resvg. Strichfarbe ist ein Mittelton, der auf hellem und dunklem Vorschau-Hintergrund lesbar ist. Alternativen: Crate `dxf` (umfangreich, eigenes Objektmodell) – für Vorschau und Maße unnötig schwer.
- Daten-Migration `reprocess_lightburn_dxf` setzt bestehende `.lbrn`/`.lbrn2`/`.dxf` einmalig auf „pending“, damit sie die neuen Handler durchlaufen.

## D24 – Vorschauen auf den Inhalt zuschneiden
- Technische Vorschaubilder (alles außer PNG/JPEG/WebP-Dateien, also Fotos) werden auf den Inhalt zugeschnitten, mit 6 % Rand. Hintergrund-Erkennung: transparent, einfarbig oder vertikaler Verlauf (FreeCAD) – modelliert als Verlauf zwischen oberster und unterster Zeile, Toleranz 24 je Kanal; nur wenn ≥ 85 % des Randes dazu passen, sonst wird nichts geschnitten. Der Hintergrund selbst bleibt (auf dem dunklen Theme wären schwarze Laser-Linien sonst unsichtbar).
- SVG: zweiter Render-Durchgang, gezoomt auf den sichtbaren Inhalt (begrenzt auf die Zeichenfläche), damit kleine Motive auf großer Fläche scharf bleiben.
- Browser-gerenderte STL/3MF-Vorschauen werden beim Hochladen ebenso zugeschnitten.
- Daten-Migration `reprocess_trimmed_previews` erzeugt bestehende technische Vorschauen neu und verwirft Browser-Vorschauen (werden beim nächsten Anzeigen neu gerendert).

## D25 – Filter-UX überarbeitet
- **Problem:** Kategorien standen doppelt (Seitenleiste = Navigation, Filterspalte = Filter), Ausschließen war nur durch mehrfaches Klicken erreichbar, aktive Filter nur als Syntax sichtbar.
- **Entscheidung:** Kategorien ausschließlich als Leiste über den Ergebnissen (Klick = nur diese, Strg/⌘/Umschalt = mehrere; Zahlen disjunktiv, „Alle“ = Treffer ohne Kategoriefilter). Die Seitenleiste enthält nur Orte (Alle, Favoriten, Collections, Tags, Fehlende Dateien, Libraries, Einstellungen). Aktive Filter als Chips (entfernbar, „Alle Filter entfernen“ behält die Suchwörter); eingeschlossene Kategorien haben keinen Chip, weil die Leiste sie zeigt. Filterspalte: einklappbare Gruppen (Tags offen, Gruppen mit Auswahl offen), Checkbox = einschließen, eigener ⊖-Knopf = ausschließen, gewählte Werte zuerst, Tag-Suche ab 9 Tags, Schalter „alle/eines“ ab zwei gewählten Tags (neue Tags schließen sich einer aktiven ODER-Gruppe an).
- Karten zeigen die Dateiformate (bis 3, in Kategoriefarbe) statt Kategorie-Punkten; ohne Suchwörter ist die Standardsortierung „Name“.
- **Alternativen:** Kategorien in der Seitenleiste mit Mehrfachauswahl (weniger Platz, aber Navigation und Filter weiter vermischt).

## D26 – Windows-Build und Port-Wahl
- **Problem:** Test auf einem Windows-PC ohne Docker/Toolchain; auf fremden Rechnern kann 8080 belegt sein.
- **Entscheidung:** Cross-Build `x86_64-pc-windows-gnu` (mingw) als einzelne exe mit eingebetteter UI; Daten- und Konfigurationsdatei neben der exe, Browser öffnet sich unter Windows automatisch, Fehler halten das Konsolenfenster offen. Port per `--port`/`KRAMURI_PORT`/`bind`; nur der implizite Standard weicht auf bis zu 20 Folgeports aus – ein explizit gewählter Port schlägt mit klarer Meldung fehl, damit Lesezeichen/Weiterleitungen nicht still ins Leere zeigen. Standard-Bind jetzt `127.0.0.1` (ohne Passwort sonst im LAN offen); Docker setzt `0.0.0.0` weiter selbst. `dunce` statt `canonicalize`, damit Pfade nicht als `\\?\C:\…` in UI und DB landen. Handler-Unterprozesse mit `CREATE_NO_WINDOW`.
- **Alternativen:** MSVC-Build (bräuchte Windows oder xwin), Installer/Dienst (für einen Test zu schwer), zufälliger freier Port (URL nicht vorhersagbar).

## D27 – Eigene Titel
- **Entscheidung:** `design.name` bleibt der angezeigte Name (alle Leser unverändert), neue Spalte `default_name` hält den aus den Dateien abgeleiteten Namen und folgt Umbenennungen auch bei gesetztem Titel. Leerer Titel oder Titel = Default setzt zurück (`name_is_auto` wieder an). Die Suche indexiert beide Namen in der Namensspalte (gleiches Ranking). Altbestand: Default = Name automatischer Designs bzw. abgeleiteter Name der ältesten Datei.
- **Alternativen:** `custom_name` nullable + `COALESCE` überall (sauberer, aber jede Abfrage/Sortierung müsste angepasst werden).

## D28 – Vorschau- und Upload-Ordner auslagerbar
- **Kontext:** Typische Test-Installation: Kramuri auf einem Windows-PC, Libraries auf dem NAS. Bei großen Sammlungen (bis 500.000 Projekte) sind Vorschauen (zweistellige GB) und Uploads der große Teil des Datenverzeichnisses.
- **Entscheidung:** `preview_dir`/`upload_dir` (Env, TOML, CLI) zusätzlich zu `data_dir`; Default unverändert im Datenverzeichnis. Ohne Konfigurationswert auch in den Einstellungen zur Laufzeit wählbar (`instance_setting.storage.*`, Konfiguration hat Vorrang und sperrt das Feld wie beim Passwort); die wirksamen Ordner liegen in `App::dirs` statt in der unveränderlichen `Config`. Gewählte Ordner müssen existieren, beschreibbar sein und dürfen sich nicht mit Libraries oder dem jeweils anderen Ordner überschneiden. Eine Vorschau, deren Datei fehlt, wird beim Abruf neu eingeplant (fängt Jobs ab, die während des Umschaltens noch in den alten Ordner schreiben). Die Datenbank bleibt immer im Datenverzeichnis: SQLite auf Netzwerkfreigaben ist wegen unzuverlässiger Sperren nicht sicher, WAL funktioniert dort laut SQLite-Doku gar nicht.
- **Wechsel ohne Datenverlust:** Vorschauen – beim Start wird der Ordner mit dem des letzten Starts verglichen (`instance_setting.preview_dir`); nur im neuen Ordner fehlende Vorschauen werden neu erzeugt (Client-Renders wieder vom Browser). Uploads – die verwaltete Library nutzt jetzt dieselbe Offline-Erkennung wie externe (D6): leerer Ordner bei indexierten Dateien = offline, statt alles als fehlend zu markieren und nach der Frist zu löschen; Uploads sind dann gesperrt (409), sonst würde der Ordner „online“ und die noch nicht kopierten Dateien fehlend. ZIP-Import verschiebt aus dem lokalen Temp-Ordner, bei anderem Dateisystem per Kopieren.
- **Alternativen:** Ganzes Datenverzeichnis aufs NAS (DB-Risiko), automatisches Umkopieren beim Start (bei zweistelligen GB über das Netz unberechenbar lange, ohne Rückmeldung).

## D29 – Automatische Gruppierung und Korrektur pro Ordner
- **Kontext:** Gekaufte/geladene Packs sind uneinheitlich: im selben Ordner liegt ein Modell flach, das nächste in `Fotos/` + `<Modellname>/`, ein drittes ist eine Sammlung. Jede ordnerweite Strategie (Dateiname, Ordner, Ordner mit Unterordnern) produziert dort falsche Designs.
- **Entscheidung:** Strategie `auto` (`library/auto.rs`). Ein Ordner ist ein Projekt, wenn seine Unterordner erklärbar sind – Rollen-Name (Fotos, Plantillas, Formate, Teile, Maße …, wortweise geprüft) oder dem Ordnernamen ähnlich –, höchstens zwei unerklärte toleriert (nur neben eigenen Dateien oder erklärten Unterordnern), unterhalb keine Sammlung (> 2 unerklärte Unterordner), kein leerer Hüllordner, ein Blattordner nicht nach Motiv-Sammlung/Formatsatz aussieht und höchstens 2000 Dateien. Der oberste Projektordner unter dem Ordner, auf dem `auto` gilt, wird ein Design; der Ordner selbst nie (Library-Wurzel bzw. „enthält mehrere Designs“). Kalibriert an echten Packs (Puzzles, PACK CARS, card invitations). Korrektur als Ordner-Einstellung statt pro Datei: `whole` (Ordner = ein Design) bzw. `auto` auf dem Ordner (Sammlung), damit sie Rescans und neue Dateien überlebt. Gespeichert über `subfolders` = 2/3 (ältere Versionen lesen beides als `tree`).
- **Alternativen:** Mehr Strategien zur Auswahl (Nutzer kommen schon mit drei Optionen bei echten Daten nicht zurecht), Korrektur nur per Zusammenführen/Herauslösen (friert Dateien ein, neue Dateien landen wieder falsch).


## D30 – API für externe Tools
- **Kontext:** Andere Tools (zuerst shapesmith, eine reine Browser-App, auch per `file://`) sollen Dateien an Kramuri schicken. Die bestehende API hängt an Session-Cookie und CSRF und ist damit nur für die eigene Oberfläche nutzbar.
- **Entscheidung:** Eigener Router `/api/v1` mit `GET /ping` und `POST /import`, Anmeldung nur per `Authorization: Bearer <API-Token>`. Tokens werden in den Einstellungen erstellt (nur einmal angezeigt, in der DB nur als blake3-Hash) und widerrufen. Ein Token ist **immer** nötig, auch auf einer Instanz ohne Passwort, und gilt nur für `/api/v1` – nicht für die übrige API. Ein Passwortwechsel widerruft Tokens nicht.
- **CORS:** Nur für `/api/v1`, `Access-Control-Allow-Origin: *` ohne Credentials. Das ist sicher, weil dort keine Cookies ausgewertet werden: eine fremde Seite kommt ohne Token nicht weiter. `Access-Control-Allow-Private-Network: true` für Chrome (öffentliche Seite → localhost/LAN). Die CORS-Schicht liegt außerhalb der Token-Prüfung, damit auch Fehlerantworten lesbar sind. Grenzen: eine per https ausgelieferte Tool-Seite kann eine Kramuri-Instanz im LAN über plain http nicht erreichen (Mixed Content), nur `http://localhost` geht.
- **Import:** Ein Projekt eines Tools ist `(app, external_id)` (`design_source`). Erneutes Senden ersetzt die Dateien des letzten Imports (`import_file`) im selben Design – in einer Transaktion, damit das Design zwischendurch nicht als leer gelöscht wird. Was der Nutzer geändert hat, bleibt: selbst hinzugefügte Dateien, ein von Hand gewähltes Titelbild (ersetzt wird nur, wenn es leer ist oder eine alte Import-Datei war), ein eigener Titel (der Name folgt nur, solange er dem Standardnamen entspricht; der Standardname folgt immer), eine ausgefüllte Beschreibung, Tags (werden nur hinzugefügt; vom Nutzer entfernte kommen wegen der Tombstones nicht wieder). Importierte Tags sind `manual`, weil `design_tag.source` per CHECK auf `manual`/`auto_folder` beschränkt ist. Zusammenführen nimmt die Verknüpfung mit; ein gelöschtes Design wird beim nächsten Senden neu angelegt.
- **Alternativen:** Bearer-Token zusätzlich für die ganze API (größere Angriffsfläche, CSRF-Ausnahmen überall), Re-Send immer als neues Design (Duplikate bei jeder Iteration), Abgleich über Dateinamen/Hash statt Projekt-ID (bricht bei jeder Änderung).
