# Changelog (Deutsch)

Deutsche Fassung von [CHANGELOG.md](CHANGELOG.md); daraus entstehen die deutschen Release Notes, die Kramuri im Update-Hinweis anzeigt. Ab Version 1.1.0 gepflegt.

## [1.2.0] – 2026-12-10

### Neu
- „Öffnen mit“ in der Dateiliste. Einstellungen → Externe Programme: Programm hinzufügen, indem man seine Datei wählt (.exe, Mac-App, Programm oder AppImage); für LightBurn, FreeCAD, Inkscape, OrcaSlicer, Bambu Studio und PrusaSlicer sind Name und Dateitypen schon ausgefüllt, und Kramuri schlägt vor, was es findet. In einem Browser auf dem Rechner, auf dem Kramuri läuft, startet Kramuri das Programm mit der Datei. Von einem anderen Rechner aus öffnen OrcaSlicer und Bambu Studio (nur 3MF) die Datei über ihren eigenen Link.

### Geändert
- Die Duplikate-Seite hat zwei Abschnitte: „Komplett doppelte Designs“ (jede Datei gibt es auch woanders, das ganze Design kann ohne Inhaltsverlust weg) und „Gleiche Dateien in verschiedenen Designs“ (Designs, die einzelne Dateien teilen, aber auch eigene haben). Eine Datei erscheint nur noch in einem davon. Das Abzeichen „Vollständige Kopie“ heißt jetzt „Komplett doppelt“.
- Duplikate: Kopien in deinen eigenen Ordnern werden „in Kramuri ausgeblendet“ statt „entfernt“ (die Dateien bleiben auf der Festplatte; der Dialog hat „Im Ordner zeigen“); Kopien im Kramuri-Speicher werden „gelöscht“.
- Das Suchfeld zeigt keine Filter-Syntax mehr als Platzhalter; die Filter erklärt das Fragezeichen daneben, und eine leere Trefferliste sagt, wo gesucht wird.
- Leere Favoriten- und Tag-Seiten erklären, wie man sie füllt.
- Der Link „Nicht richtig?“ auf der Design-Seite ist wieder sichtbar, deaktivierte Knöpfe sind grau statt blass orange.
- Design-Seite: jede Datei hat einen Hauptknopf („In OrcaSlicer öffnen“, „Öffnen“ oder „Herunterladen“), die übrigen Aktionen liegen im „⋯“-Menü, und der Pfad steht relativ zur Library. Beschreibung, Tags und Collections teilen sich ein kompaktes Feld mit „hinzufügen“-Links, die Galerie ist niedriger und „Manifest exportieren“ liegt im „⋯“-Menü oben – die Dateiliste beginnt dadurch weiter oben.

## [1.1.0] – 2026-12-09

### Neu
- Update-Hinweis: Kramuri fragt einmal am Tag bei GitHub nach neuen Versionen (Einstellungen → Updates, dort oder mit `KRAMURI_UPDATE_CHECK=false` abschaltbar; es werden keine Daten über die Installation übertragen). Eine neue Version erscheint in der Seitenleiste, mit Release Notes in der Sprache der Oberfläche.
- Windows: „Jetzt aktualisieren“ sichert die Datenbank, lädt das neue Paket, prüft die Prüfsumme, ersetzt `kramuri.exe` und startet neu.
- Linux-Pakete für Debian 12+, Ubuntu 22.04+, Linux Mint 21+ und Raspberry Pi OS (64 Bit): `kramuri_<version>_amd64.deb` und `_arm64.deb` in den Releases. Auf dem Desktop läuft Kramuri als eigener Benutzer und startet mit jeder Anmeldung (Eintrag „Kramuri“ im Anwendungsmenü); auf Servern und dem Raspberry Pi läuft es mit `sudo systemctl enable --now kramuri` als Systemdienst. Der Update-Hinweis zeigt das passende Paket und den Installationsbefehl.
- Container-Image in der GitHub Container Registry für amd64 und arm64: `docker run … ghcr.io/nyrosmith/kramuri:latest`, selbst bauen ist nicht mehr nötig. Im Container zeigt der Update-Hinweis den passenden `docker pull`-Befehl.
- Duplikate-Seite (Seitenleiste „Duplikate“): Designs mit gleichen Dateien, gruppiert nach den beteiligten Designs und sortiert nach doppeltem Speicherplatz. Pro Gruppe: Designs zusammenführen, Gruppe ignorieren (sie erscheint wieder, wenn der Inhalt in einem weiteren Design auftaucht; ignorierte Gruppen haben eine eigene Ansicht) oder eine Kopie entfernen – in externen Libraries nimmt Kramuri sie aus dem Index und trägt eine Ausnahme in der Library ein (die Dateien bleiben auf der Festplatte), im Kramuri-Speicher wird sie gelöscht. Wird die Datei auf der Festplatte gelöscht, verschwindet auch die Ausnahme wieder. Die Design-Seite verlinkt auf ihre Duplikate.

### Geändert
- Gruppierung korrigieren beginnt beim Problem: „Gruppierung korrigieren“ fragt, was nicht stimmt – es fehlen Dateien (ein oder mehrere Designs zusammenführen, mit Vorschlägen aus bis zu einem Ordner Umkreis, ähnliche Namen zuerst), hier ist zu viel drin (nach Dateiname, jede Datei einzeln oder ausgewählte Dateien aufteilen) oder der ganze Ordner ist falsch (Ordner-Regel). Die Ordner-Regel zeigt die Designs des Ordners jetzt und danach statt nur Kennzahlen.
- Die Design-Seite erklärt, warum ihre Dateien ein Design bilden (z. B. „Projektordner „Fuchs“ · Automatisch, Library-Standard“) – so ist klar, ob eine Einzelkorrektur oder eine Ordner-Regel passt.
- Die Gruppierungs-Optionen in den Library-Einstellungen zeigen an einem Beispielordner, was sie bewirken und wann sie passen.
- Von Hand zugeordnete Dateien lassen sich wieder der automatischen Gruppierung übergeben („Wieder automatisch“).
- Design-Karten zeigen, wie viele Dateien doppelt sind („2 Dateien doppelt“, „Vollständige Kopie“) statt nur „Duplikat“; der Filter heißt „Mit doppelten Dateien“ und verlinkt auf die Duplikate-Seite.
- Fehlende Dateien zählen nicht mehr als Duplikat; ignorierte Duplikate werden auf den Karten und im Filter `status:duplikat` nicht mehr markiert.
- Ein Ignore-Muster, das mit `/` beginnt, gilt jetzt nur ab dem Library-Ordner (wie in `.gitignore`): `/alt.svg` trifft nur die Datei im obersten Ordner, nicht mehr jede `alt.svg`.
