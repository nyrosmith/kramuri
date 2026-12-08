# Changelog (Deutsch)

Deutsche Fassung von [CHANGELOG.md](CHANGELOG.md); daraus entstehen die deutschen Release Notes, die Kramuri im Update-Hinweis anzeigt. Ab Version 1.1.0 gepflegt.

## [Unreleased]

### Neu
- Update-Hinweis: Kramuri fragt einmal am Tag bei GitHub nach neuen Versionen (Einstellungen → Updates, dort oder mit `KRAMURI_UPDATE_CHECK=false` abschaltbar; es werden keine Daten über die Installation übertragen). Eine neue Version erscheint in der Seitenleiste, mit Release Notes in der Sprache der Oberfläche.
- Windows: „Jetzt aktualisieren“ sichert die Datenbank, lädt das neue Paket, prüft die Prüfsumme, ersetzt `kramuri.exe` und startet neu. Unter Docker erklärt der Hinweis, wie das Image neu gebaut wird.
- Linux-Pakete für Debian 12+, Ubuntu 22.04+, Linux Mint 21+ und Raspberry Pi OS (64 Bit): `kramuri_<version>_amd64.deb` und `_arm64.deb` in den Releases. Auf dem Desktop läuft Kramuri als eigener Benutzer und startet mit jeder Anmeldung (Eintrag „Kramuri“ im Anwendungsmenü); auf Servern und dem Raspberry Pi läuft es mit `sudo systemctl enable --now kramuri` als Systemdienst. Der Update-Hinweis zeigt das passende Paket und den Installationsbefehl.
