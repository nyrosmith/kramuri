# DesignManifest (version 1)

The `DesignManifest` describes a design with all its descriptive metadata and its file list. In the MVP it is used for export (detail page → "Export manifest", and as `kramuri-manifest.json` in every design ZIP). Later it will become a sidecar and exchange format – the schema is therefore stable.

## Compatibility rules

- `version` is only increased for incompatible changes (field removed, meaning changed).
- New fields are optional; readers must ignore unknown fields.
- Missing optional fields have the defaults listed below.

## Example

```json
{
  "$schema": "https://kramuri.invalid/schema/design-manifest",
  "version": 1,
  "name": "Fox",
  "description": "Sign for the workshop door",
  "source": "https://example.org/fox",
  "license": "CC-BY-4.0",
  "tags": ["wood", "animal"],
  "cover": "fox.jpg",
  "files": [
    {
      "path": "fox.svg",
      "hash": "blake3:6a1e…",
      "size": 18234,
      "type": "svg",
      "category": "vector"
    },
    {
      "path": "fox.jpg",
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

## Fields

| Field | Type | Required | Meaning |
|---|---|---|---|
| `$schema` | string | yes | Format identifier |
| `version` | number | yes | Schema version, currently `1` |
| `name` | string | yes | Design name |
| `description` | string | no (`""`) | Description (free text) |
| `source` | string | no (`""`) | Source, URL or free text |
| `license` | string | no (`""`) | License (free text, e.g. SPDX identifier) |
| `tags` | string[] | no (`[]`) | Normalized tags (lowercase, NFC, trimmed). `:` is reserved for structured tags. |
| `cover` | string | no | `path` of the manually chosen cover file; absent when chosen automatically |
| `files` | object[] | yes | Files of the design |
| `files[].path` | string | yes | Relative, `/`-separated path within the design (identical to the path in the design ZIP). Files of the managed library keep their subfolders, files of external libraries keep their file name; collisions get ` (2)`. |
| `files[].hash` | string | no | `blake3:<hex>` of the content; absent if not yet computed |
| `files[].size` | number | yes | Size in bytes |
| `files[].type` | string | yes | File type ID from the registry (`svg`, `lbrn2`, `fcstd`, `step`, `stl`, `3mf`, `gcode`, `png`, `jpeg`, …, `unknown`) |
| `files[].category` | string | yes | Category ID (`cad`, `mesh`, `vector`, `machine_code`, `image`, `document`, `other`) |
| `created_at`, `updated_at` | number | yes | Unix time (seconds) of the design |
| `exported_at` | number | yes | Unix time of the export |
| `generator` | string | yes | Generating software and version |

Categories of the design are not stored – they result from the files.
