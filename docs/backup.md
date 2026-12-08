# Backup und Wiederherstellung

## Was gesichert werden muss

Alles liegt im Datenverzeichnis (`KRAMURI_DATA_DIR`, im Container `/data`):

| Pfad | Inhalt | Sichern? |
|---|---|---|
| `kramuri.db` (+ `-wal`, `-shm`) | Datenbank: Designs, Tags, Collections, Favoriten, Metadaten, Zuordnungen, Einstellungen | **ja** – das Wichtigste |
| `managed/` | Hochgeladene und importierte Dateien | **ja** |
| `themes/` | Eigene Theme-Dateien | ja |
| `kramuri.toml` | Konfiguration (falls verwendet) | ja |
| `previews/` | Vorschau-Cache | nein – wird bei Bedarf neu erzeugt |
| `tmp/` | Temporäre Dateien | nein |

Externe Libraries sichert man wie bisher; Kramuri verändert sie nicht.

## Sicherung in der Oberfläche

Unter **Einstellungen → Sicherung**:

- **Jetzt sichern** legt sofort eine Kopie der Datenbank an (`kramuri-JJJJMMTT-HHMMSS-manual.db`, Zeit in UTC).
- **Automatisch sichern**: aus (Standard), alle 6 Stunden, täglich oder wöchentlich. Von den automatischen Sicherungen (`…-auto.db`) bleiben die letzten N, ältere werden gelöscht; manuelle Sicherungen werden nie automatisch gelöscht.
- **Speicherort**: Standard `<Datenverzeichnis>/backups`, wählbar – sinnvoll ist ein anderes Laufwerk oder das NAS.
- Sicherungen lassen sich dort auch herunterladen.

Gesichert wird nur die Datenbank (wie unten mit `kramuri backup`); `managed/` und `themes/` gehören zusätzlich ins eigene Backup.

## Datenbank im laufenden Betrieb sichern

Die Datenbank läuft im WAL-Modus. Einfaches Kopieren der `.db`-Datei während des Betriebs kann ein inkonsistentes Backup ergeben. Konsistent ist:

```sh
# im Container
docker exec kramuri kramuri backup /data/backup-$(date +%F).db
# ohne Container
KRAMURI_DATA_DIR=/pfad/zu/data kramuri backup /pfad/backup.db
```

`kramuri backup` nutzt `VACUUM INTO` und erzeugt eine kompakte, in sich konsistente Kopie, während der Server weiterläuft. Alternativ auf dem Host mit dem SQLite-CLI: `sqlite3 kramuri.db ".backup backup.db"`.

Danach `managed/`, `themes/` und die Backup-Datei mit dem üblichen Werkzeug (restic, borg, rsync …) wegsichern. Liegt die Backup-Datei im Datenverzeichnis, alte Stände regelmäßig löschen.

Alternative ohne Kommando: Container stoppen, das ganze Datenverzeichnis kopieren, Container starten.

## Wiederherstellen

1. Kramuri stoppen.
2. Datenverzeichnis leeren bzw. neu anlegen.
3. Die Backup-Datei als `kramuri.db` ablegen (keine alten `kramuri.db-wal`/`-shm` daneben liegen lassen), `managed/` und `themes/` zurückkopieren.
4. Kramuri starten. Fehlende Vorschauen werden im Hintergrund neu erzeugt; externe Libraries werden beim Start gescannt.

Ein Backup einer älteren Version kann mit einer neueren Version geöffnet werden – die Migrationen laufen beim Start automatisch und sind nur vorwärtsgerichtet. Der umgekehrte Weg (neueres Backup in ältere Version) wird nicht unterstützt.

Liegen externe Libraries nach der Wiederherstellung unter anderen Pfaden, den Pfad in **Libraries → Bearbeiten** anpassen. Dateien werden über ihren relativen Pfad wiedergefunden, verschobene über den Inhalts-Hash.
