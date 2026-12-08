# Changelog

Alle nennenswerten Änderungen. Format angelehnt an [Keep a Changelog](https://keepachangelog.com/de/1.1.0/).

## [1.0.0] – 2026-12-08

### Neu
- Veröffentlicht unter der MIT-Lizenz.
- API für externe Tools: In den Einstellungen unter „Externe Tools“ API-Tokens erstellen und widerrufen. Mit einem Token können andere Programme über `POST /api/v1/import` Dateien samt Name, Tags, Beschreibung und Titelbild schicken; erneutes Senden desselben Projekts aktualisiert das Design, eigene Änderungen (Titel, Titelbild, Tags, zusätzliche Dateien) bleiben. Erster Nutzer: shapesmith („An Kramuri senden“).

## [0.4.0] – 2026-10-05

### Neu
- Gruppierung „Automatisch“ (Standard für neue Libraries): erkennt Projektordner unabhängig vom Aufbau – flach (`Bicycle/`) oder mit Unterordnern wie `Fotos/`, `Autocad_Plantillas/`, `Instructions/` oder einem gleichnamigen Unterordner – als je ein Design. Sammlungen (`Disney/` mit mehreren Figuren, Ordner voller einzelner Motive) werden aufgeteilt, lose Dateien nach Dateiname gruppiert, leere Hüllordner (`Pack/Pack/`) übersprungen. Bestehende Libraries behalten ihre Einstellung.
- „Gruppierung korrigieren“ im Design: Ordner per Pfad wählen und festlegen, ob er ein Design ist („Ganzer Ordner = ein Design“, neu auch in der Ordnerliste der Library) oder mehrere enthält; mit Vorschau, gilt dauerhaft auch für neue Dateien.
- Automatische Gruppierung erkennt nach Format aufgeteilte Packs (`Graphics/{GRAPHICS AI, GRAPHICS CDR, GRAPHICS DXF …}`, `DXF - 140`, `SVG - 140`): gleich benannte bzw. gleich nummerierte Motive aus allen Format-Ordnern bilden je ein Design, statt eines Riesen-Designs. Materialstärken im Dateinamen (`3mm`, `3,175mm`) zählen dabei nicht als Unterschied. Teile- und Ebenen-Ordner innerhalb eines Projekts bleiben Teil des Projekts.
- macOS-Reste (`.DS_Store`, auch als `(1).DS_Store` kopiert) werden in allen Libraries ignoriert. Dateien, die durch ein neues Ausschluss-Muster wegfallen, verschwinden beim nächsten Scan aus dem Index, statt als „fehlend“ aufzutauchen.
- Windows-Paket: der Ordner im ZIP heißt immer „Kramuri“ (nur der ZIP-Name trägt die Version). Update = neues ZIP über den bestehenden Ordner entpacken; `data`, eigene `kramuri.toml` und Verknüpfungen bleiben. Umstieg von 0.3.0 und älter: `data` einmalig aus dem alten Versions-Ordner in „Kramuri“ verschieben.
- Library-Übersicht: die eigene Ablage von Kramuri (bisher „Uploads“) erscheint als schmale Zeile unter den Libraries – „Kramuri-Ablage – hochgeladene Dateien und Fotos“ mit Anzahl, Größe und Link zum Speicherort; Zustand nur, wenn etwas nicht stimmt.
- „Zusammenführen …“ im Design: anderes Design suchen (vorgeschlagen werden Designs aus dem übergeordneten Ordner) und in dieses holen.

## [0.3.0] – 2026-09-29

### Neu
- Library-Übersicht: Karten im Raster nebeneinander; ein Status pro Library („Aktuell“, „Scannt …“, „Wartet“, „Offline“) statt „Online“ und Zustand getrennt; „gescannt vor …“ zählt mit, solange die Seite offen ist. Auf der Karte nur noch „Scannen“ und „Bearbeiten“; „Vorschauen neu erzeugen“ und „Library entfernen“ im Bearbeiten-Dialog.
- Erreichbarkeit live: alle 2 Minuten wird ohne Scan geprüft, ob der Library-Ordner erreichbar ist (z. B. NAS nicht eingehängt); kommt er zurück, wird gescannt.
- „Öffnen“ und „Im Ordner zeigen“ an jeder Datei, wenn der Browser auf demselben Rechner wie Kramuri läuft (Programm des Systems bzw. Explorer/Finder/Dateimanager mit markierter Datei). Nur für bekannte Dateitypen, nie für unbekannte (mögliche Programme).
- Sicherung unter Einstellungen → Sicherung: „Jetzt sichern“, automatisch (standardmäßig aus; alle 6 Std., täglich, wöchentlich) mit einstellbarer Anzahl und Speicherort, Download der Sicherungen.
- Vorschauen für DWG (eingebettetes AutoCAD-Vorschaubild, dunkler AutoCAD-Hintergrund entfernt und pixelgenau verdoppelt), Illustrator/EPS (XMP-Vorschaubild) und binäre DXF-Dateien.
- Fehlende Dateien lassen sich sofort „aus Kramuri entfernen“ (einzeln oder alle), statt die Frist abzuwarten; auf der Platte wird nichts gelöscht. Die Bestätigung nennt Designs, die dabei ganz wegfallen.
- Probleme quittieren: unwichtige Probleme (z. B. fehlende Vorschau einer seltenen Format-Variante) pro Datei oder gesammelt als bekannt markieren; sie zählen nicht mehr, bleiben einsehbar und tauchen wieder auf, wenn die Datei anders scheitert. Probleme werden auch im Design angezeigt (Hinweis im Kopf, Erklärung an der Datei).
- Dateien eines Designs in fester Reihenfolge: erst Konstruktionsdateien (Laser/Vektor, CAD, 3D, Maschinencode), dann Bilder, dann Dokumente und Sonstiges; innerhalb natürlich sortiert (`2.jpg` vor `10.jpg`). Gilt auch für Galerie und Vorschau-Leiste.
- CorelDRAW (`.cdr`) mit eingebettetem Vorschaubild, Illustrator (`.ai`) und DWG werden als Konstruktionsdateien erkannt (vorher „zip“, „PDF“ bzw. unbekannt); bestehende Dateien werden beim Update umgestellt.
- Library-Übersicht neu gestaltet: Kennzahlen (Designs, Dateien, Gruppierung, Probleme, fehlende Dateien) als Kacheln, farbiger Rand für den Zustand (läuft, Probleme, offline), Statuszeile mit aktuellem Vorgang („Wird gescannt … 1.240 Dateien gefunden“, „Wartet auf Scan von …“, ausstehende Vorschauen) und letztem Scan als relative Zeit mit Ergebnis („vor 5 Min.: 12 neu, 1 fehlend“). Probleme anklickbar: Liste der betroffenen Dateien mit Erklärung, Einordnung und „Erneut verarbeiten“.
- Logging für Fehlersuche: Log-Dateien in `<Datenverzeichnis>/logs` (täglich, 14 Tage), Abstürze mit Stacktrace, Scan-Start/-Ende mit Dauer, Wartezeiten auf laufende Scans, Serverfehler und langsame Anfragen; Fehler der Weboberfläche landen im Server-Log. Diagnose-Paket (ZIP mit Logs und Zustand) unter Einstellungen → Wartung.
- Sure Cuts A Lot (`.scut`): gerenderte Vorschau der Schneidpfade, Maße und Mattengröße. Silhouette Studio (`.studio`), Graphtec (`.GSD`) und EPS werden als eigene Dateitypen erkannt (ohne Vorschau). Bereits indexierte Dateien werden beim Update umgestellt.
- Vorschau der Gruppierung beim Hinzufügen einer Library und pro Ordner: für jede Option Anzahl der Designs, größte Designs und Warnungen (Riesen-Design, Motiv-Sammlung als ein Design, zersplitterte Dateien) samt Empfehlung, die bei neuen Libraries vorausgewählt wird. Es wird nichts geschrieben.
- Ordner-Filter in der Filterspalte ist standardmäßig ausgeblendet; einschaltbar unter Einstellungen → Darstellung (bei aktivem Ordner-Filter bleibt er sichtbar).
- Neues Icon und Logo (Sortierkasten): Favicon, Web-App-Manifest, Apple-Touch-Icon, Programm-Icon der `kramuri.exe`, Logo in Seitenleiste, Login und README. Quelldateien unter `packaging/icons/`.
- Standard-Themes auf die Icon-Farben abgestimmt: Navy-Grautöne statt Grün-Grau, Orange als Akzent (im hellen Theme abgedunkelt für ausreichenden Kontrast), Türkis für den Fokus.
- Galerie auf der Detailseite: Bilder per Pfeil-Knöpfen, Pfeiltasten ←/→ oder Wischen durchschalten (rundherum), Dateiname und Position („3 / 12“) im Bild, aktives Vorschaubild scrollt mit.
- Vollbild-Ansicht: Klick aufs Bild oder Vollbild-Knopf; Fotos in Originalauflösung (Vorschau erscheint sofort, Original blendet ein), durchschalten per Pfeilen/←/→/Wischen, Esc schließt. Neues Theme-Token `color-backdrop`.
- Anzahl der Collections in Seitenleiste und Übersicht; Anzahl der Designs pro Collection auch auf der Collection-Seite und im Dialog „Zu Collection hinzufügen“.
- Vorschaubilder und Uploads können außerhalb des Datenverzeichnisses liegen, z. B. auf einem NAS – umschaltbar im laufenden Betrieb unter Einstellungen → Speicherorte oder fest per `KRAMURI_PREVIEW_DIR`, `KRAMURI_UPLOAD_DIR`, `--preview-dir`, `--upload-dir`; die Datenbank bleibt lokal. Nach einem Wechsel werden fehlende Vorschauen neu erzeugt; ein noch leerer Upload-Ordner gilt als offline, statt Uploads als fehlend zu markieren.
- Gruppierung „Ordner mit Unterordnern als Design“: der oberste Ordner mit eigenen Dateien bildet samt Unterordnern (z. B. `Anleitung/`) ein Design; leere Zwischenordner zählen nicht. Pro Library oder Ordner wählbar.
- PDFs lassen sich auf der Detailseite per „Ansehen“ im PDF-Viewer des Browsers öffnen (neuer Tab), ohne Download.
- Detailseite zeigt bei jeder Datei den vollständigen Speicherort (anklickbar zum Markieren, mit Kopier-Knopf).
- SVG-Vorschauen: Haarlinien (z. B. Schneidkonturen aus CorelDRAW) werden sichtbar gemacht. Bestehende SVG-Vorschauen werden beim Update neu erzeugt.

### Behoben
- Libraries-Seite: Antwortet der Server nicht, werden die Karten als veraltet markiert („Keine Verbindung“, Stand von …) statt weiter „Aktuell“ zu zeigen.
- „Zurück“ auf der Detailseite führt bei direkt geöffneten Designs (Link, Lesezeichen) zur Startseite statt nichts zu tun.
- Kontrast der Vorschauen: Transparente Vorschaubilder (z. B. PNG mit dunklen Linien, SVG, DXF) bekommen einen Hintergrund passend zum Inhalt – dunkle Linien auf Weiß, helle Inhalte auf Dunkelblau – statt im dunklen Theme auf dunklem Grund zu verschwinden. Dünne Linien großer Bilder bleiben beim Verkleinern erhalten. Bestehende Vorschauen werden beim Update neu erzeugt. Zahlen in der Kategorie-Leiste besser lesbar.
- Entfernen einer Library wartete auf einen laufenden Scan (z. B. eines NAS-Ordners) und endete im Browser mit „NetworkError“. Jetzt läuft es im Hintergrund („Wird entfernt …“), bricht einen Scan dieser Library ab und wird nach einem Neustart fortgesetzt. Längere Änderungen (Gruppierung, Neu zuordnen, Upload-Ordner) laufen zu Ende, auch wenn der Browser die Verbindung verliert.
- Windows: Ein Klick ins Konsolenfenster (Auswahlmodus) konnte den Server anhalten; der Auswahlmodus ist abgeschaltet.
- Verständliche Meldung, wenn der Server nicht antwortet.
- Kategorie-Leiste: Badges brechen um statt horizontal zu scrollen; die Scrollleiste erschien beim Überfahren direkt unter den Badges.
- Windows: Libraries auf Netzwerkfreigaben wurden als `\\?\UNC\nas\freigabe` gespeichert und angezeigt, was Explorer und Dateidialoge nicht annehmen; jetzt `\\nas\freigabe` (bestehende Libraries werden beim Update umgestellt).

### Migrationen
- 0006 (`grouping_subfolders`/`subfolders`), 0007 (`last_scan_report`), 0008 (`problem_ack`) – nur ergänzend. Einmalige Daten-Migration: SVG-Vorschauen neu erzeugen, UNC-Pfade von Libraries umstellen.

## [0.2.0] – 2026-09-29

### Neu
- FreeCAD-Exporte (`Dokument-Body.stl`, `.step`, `.3mf`, `.obj`) werden dem Design ihres `Dokument.FCStd` zugeordnet; bestehende Libraries werden beim Update einmalig neu gruppiert.
- Ordnerpfade sind durchsuchbar (inkl. Teilwörter und Tippfehler); Treffer nur im Ordnerpfad ranken nach Namens-, Tag- und Dateinamen-Treffern. Neuer Filter `ordner:`/`folder:` und Ordner-Facette mit Drill-down.
- Ordnernamen als Tags (Opt-in pro Library) mit Ignore-Liste und Vorschau vor dem Anwenden; automatisch vergebene Tags sind markiert, vom User entfernte kommen nicht zurück, alle lassen sich gesammelt entfernen.
- Umbenennen/Verschieben: Rename-Events des Watchers werden ohne erneutes Hashen übernommen, auch für ganze Ordner; der Rescan hasht nur noch Kandidaten mit gleicher Größe und Änderungszeit. Ordner-Einstellungen wandern mit (verwaiste Einstellungen lassen sich neu zuweisen). Automatische Design-Namen folgen Umbenennungen, bis der Name bearbeitet wird. Dateien lassen sich über Library-Grenzen hinweg wiederfinden.
- Neu zuordnen: Fehlende Dateien können auf der Detailseite und in der neuen Ansicht „Fehlende Dateien“ einer vorhandenen Datei zugeordnet werden – mit Vorschlägen nach Plausibilität; dabei werden Designs samt Metadaten zusammengeführt.
- Ordner für neue Libraries werden in einem Ordner-Browser ausgewählt statt als Pfad eingetippt.
- `scripts/run-local.sh` startet eine lokale Testinstanz (Port 8090).
- Fotos (z. B. vom fertigen Stück) lassen sich auf der Detailseite per „Foto hinzufügen“ oder Drag & Drop auf die Vorschau hochladen; sie werden Titelbild.
- Übersichtlichere Filter: Kategorien als Leiste über den Ergebnissen (statt doppelt in Seitenleiste und Filterspalte), aktive Filter als entfernbare Chips, Filtergruppen einklappbar mit Checkbox zum Einschließen und eigenem Knopf zum Ausschließen, Tag-Suche und sichtbarer Schalter „alle/eines“. Karten zeigen die Dateiformate statt Farbpunkten. Seitenleiste nur noch mit Orten, inkl. „Fehlende Dateien“.
- LightBurn-Projekte (`.lbrn2`, `.lbrn` best effort): eingebettetes Vorschaubild, Layer mit Leistung/Geschwindigkeit, Notizen (durchsuchbar). Geprüft an einer echten Datei.
- Windows: `scripts/build-windows.sh` baut ein ZIP mit `kramuri.exe` (Doppelklick startet und öffnet den Browser, Daten neben der exe), Beispielkonfiguration und Anleitung. Ordner-Browser mit Laufwerken und Windows-Pfaden.
- Port wählbar per `--port`/`KRAMURI_PORT`; ist der Standardport 8080 belegt, wird der nächste freie genommen. Neue Optionen `--bind`, `--data-dir`, `--config`, `--no-browser`, `--help`.
- Eigene Titel für Designs: der Name aus den Dateien bleibt durchsuchbar, wird unter dem Titel angezeigt und folgt weiter Umbenennungen; Titel leeren oder „Wiederherstellen“ zeigt ihn wieder an.
- DXF-Zeichnungen bekommen eine gerenderte Vorschau, Maße, Einheit, Layer und Texte (durchsuchbar).
- Vorschaubilder aus CAD-, Slicer- und Laser-Dateien sowie SVGs werden auf den Inhalt zugeschnitten: das Bauteil füllt die Vorschau und sitzt mittig (Fotos bleiben unverändert). Bestehende Vorschauen werden beim Update neu erzeugt.
- 3MF (geprüft an Bambu-Studio-Dateien): Vorschau zeigt den Bauteil-Render statt eines evtl. kleinen Designer-Fotos; Beschreibung, Lizenz und Designer werden sauber angezeigt und sind durchsuchbar.

### Geändert
- Standard-Adresse ohne Konfiguration ist `127.0.0.1:8080` (nur lokal); das Docker-Image bleibt bei `0.0.0.0:8080`.

### Migrationen
- 0002 (Suchindex neu, wird beim Start aufgebaut), 0003 (Tag-Herkunft, Tombstones, Ordner-Tag-Einstellungen), 0004 (`name_is_auto`), 0005 (`default_name`) – nur ergänzend, keine Nutzerdaten gehen verloren. Einmalige Daten-Migrationen: FreeCAD-Exporte neu gruppieren, `name_is_auto` und `default_name` ableiten, vorhandene LightBurn-/DXF-Dateien neu verarbeiten.

## [0.1.0] – 2026-09-27

Erstes Feedback-Release.

### Neu
- Libraries: bestehende Ordner (nur lesend) und verwaltete Upload-Ablage; phasenweise, fortsetzbare Initialisierung mit Fortschrittsanzeige; Watcher plus periodischer Rescan; Offline-Erkennung.
- Designs: Gruppierung nach Dateinamen-Stamm oder Ordner (pro Library und Unterordner), Zusammenführen/Aufteilen auch über Library-Grenzen, manuelle Zuordnungen bleiben erhalten.
- Verschiebe-Erkennung über blake3-Hash, fehlende Dateien mit Frist, Duplikat-Hinweise.
- Vorschauen und Metadaten für SVG, PNG/JPEG/WebP, STL, 3MF, STEP, G-Code (vorläufig), FreeCAD (vorläufig); STL/3MF-Vorschau im Browser; 3D-Viewer.
- Suche: FTS5 mit Diakritika-Entfernung, Präfix- und Teilwortsuche, Tippfehlertoleranz, „Meintest du …?“, Facetten, Filtersyntax, Sortierung.
- Tags, Favoriten, Collections mit eigener Reihenfolge.
- Upload, ZIP-Import (mit Zip-Slip-/Zip-Bomb-Schutz), Download einzelner Dateien und ganzer Designs, Export des DesignManifest v1.
- Optionales Passwort, CSRF-Schutz, Deutsch/Englisch, Hell/Dunkel, eigene Themes mit Editor, eigenes CSS.
- `kramuri backup` für konsistente Datenbank-Backups.
- Multi-Arch-Dockerfile (linux/amd64, linux/arm64).

### Verifikation
- FreeCAD- und STL-Handler an echten Dateien geprüft. G-Code- und 3MF-Handler sind vorläufig (nur synthetische Testdateien).

### Bekannte Einschränkungen
- LightBurn-Dateien ohne Vorschau und Metadaten (Handler folgt nach Prüfung echter Dateien).
- Docker-Image nur in der CI gebaut, noch nicht auf einem Raspberry Pi getestet.
- Keine Vorschau für DXF, PDF, STEP.
