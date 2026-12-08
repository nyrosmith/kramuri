# Changelog (Deutsch)

Deutsche Fassung von [CHANGELOG.md](CHANGELOG.md); daraus entstehen die deutschen Release Notes, die Kramuri im Update-Hinweis anzeigt. Ab Version 1.1.0 gepflegt.

## [Unreleased]

### Neu
- Update-Hinweis: Kramuri fragt einmal am Tag bei GitHub nach neuen Versionen (Einstellungen → Updates, dort oder mit `KRAMURI_UPDATE_CHECK=false` abschaltbar; es werden keine Daten über die Installation übertragen). Eine neue Version erscheint in der Seitenleiste, mit Release Notes in der Sprache der Oberfläche.
- Windows: „Jetzt aktualisieren“ sichert die Datenbank, lädt das neue Paket, prüft die Prüfsumme, ersetzt `kramuri.exe` und startet neu. Unter Docker erklärt der Hinweis, wie das Image neu gebaut wird.
- Linux-Pakete für Debian 12+, Ubuntu 22.04+, Linux Mint 21+ und Raspberry Pi OS (64 Bit): `kramuri_<version>_amd64.deb` und `_arm64.deb` in den Releases. Auf dem Desktop läuft Kramuri als eigener Benutzer und startet mit jeder Anmeldung (Eintrag „Kramuri“ im Anwendungsmenü); auf Servern und dem Raspberry Pi läuft es mit `sudo systemctl enable --now kramuri` als Systemdienst. Der Update-Hinweis zeigt das passende Paket und den Installationsbefehl.

### Geändert
- Gruppierung korrigieren beginnt beim Problem: „Gruppierung korrigieren“ fragt, was nicht stimmt – es fehlen Dateien (ein oder mehrere Designs zusammenführen, mit Vorschlägen aus bis zu einem Ordner Umkreis, ähnliche Namen zuerst), hier ist zu viel drin (nach Dateiname, jede Datei einzeln oder ausgewählte Dateien aufteilen) oder der ganze Ordner ist falsch (Ordner-Regel). Die Ordner-Regel zeigt die Designs des Ordners jetzt und danach statt nur Kennzahlen.
- Die Design-Seite erklärt, warum ihre Dateien ein Design bilden (z. B. „Projektordner „Fuchs“ · Automatisch, Library-Standard“) – so ist klar, ob eine Einzelkorrektur oder eine Ordner-Regel passt.
- Die Gruppierungs-Optionen in den Library-Einstellungen zeigen an einem Beispielordner, was sie bewirken und wann sie passen.
- Von Hand zugeordnete Dateien lassen sich wieder der automatischen Gruppierung übergeben („Wieder automatisch“).
