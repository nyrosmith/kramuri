# DesignManifest (Version 1)

Das `DesignManifest` beschreibt ein Design mit allen fachlichen Metadaten und seiner Dateiliste. Im MVP dient es dem Export (Detailseite → „Manifest exportieren“, und als `kramuri-manifest.json` in jedem Design-ZIP). Später wird es Sidecar- und Austauschformat – das Schema ist deshalb stabil.

## Kompatibilitätsregeln

- `version` wird nur bei inkompatiblen Änderungen erhöht (Feld entfernt, Bedeutung geändert).
- Neue Felder sind optional; Leser müssen unbekannte Felder ignorieren.
- Fehlende optionale Felder haben die unten genannten Defaults.

## Beispiel

```json
{
  "$schema": "https://kramuri.invalid/schema/design-manifest",
  "version": 1,
  "name": "Fuchs",
  "description": "Schild für die Werkstatttür",
  "source": "https://example.org/fuchs",
  "license": "CC-BY-4.0",
  "tags": ["holz", "tier"],
  "cover": "fuchs.jpg",
  "files": [
    {
      "path": "fuchs.svg",
      "hash": "blake3:6a1e…",
      "size": 18234,
      "type": "svg",
      "category": "vector"
    },
    {
      "path": "fuchs.jpg",
      "hash": "blake3:0c4f…",
      "size": 402113,
      "type": "jpeg",
      "category": "image"
    }
  ],
  "created_at": 1727340000,
  "updated_at": 1727343600,
  "exported_at": 1727350000,
  "generator": "kramuri 1.0.0"
}
```

## Felder

| Feld | Typ | Pflicht | Bedeutung |
|---|---|---|---|
| `$schema` | String | ja | Kennung des Formats |
| `version` | Zahl | ja | Schema-Version, aktuell `1` |
| `name` | String | ja | Design-Name |
| `description` | String | nein (`""`) | Beschreibung (Freitext) |
| `source` | String | nein (`""`) | Quelle, URL oder Freitext |
| `license` | String | nein (`""`) | Lizenz (Freitext, z. B. SPDX-Kennung) |
| `tags` | String[] | nein (`[]`) | Normalisierte Tags (klein, NFC, getrimmt). `:` ist für strukturierte Tags reserviert. |
| `cover` | String | nein | `path` der manuell gewählten Titelbild-Datei; fehlt bei automatischer Wahl |
| `files` | Objekt[] | ja | Dateien des Designs |
| `files[].path` | String | ja | Relativer, `/`-getrennter Pfad im Design (identisch mit dem Pfad im Design-ZIP). Dateien der Managed Library behalten ihre Unterordner, Dateien externer Libraries ihren Dateinamen; Kollisionen erhalten ` (2)`. |
| `files[].hash` | String | nein | `blake3:<hex>` des Inhalts; fehlt, wenn noch nicht berechnet |
| `files[].size` | Zahl | ja | Größe in Bytes |
| `files[].type` | String | ja | Dateityp-ID der Registry (`svg`, `lbrn2`, `fcstd`, `step`, `stl`, `3mf`, `gcode`, `png`, `jpeg`, …, `unknown`) |
| `files[].category` | String | ja | Kategorie-ID (`cad`, `mesh`, `vector`, `machine_code`, `image`, `document`, `other`) |
| `created_at`, `updated_at` | Zahl | ja | Unix-Zeit (Sekunden) des Designs |
| `exported_at` | Zahl | ja | Unix-Zeit des Exports |
| `generator` | String | ja | Erzeugende Software und Version |

Kategorien des Designs werden nicht gespeichert – sie ergeben sich aus den Dateien.
