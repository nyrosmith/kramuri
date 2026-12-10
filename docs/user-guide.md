# User guide

← [Back to README](../README.md)

## Features in detail

- **Libraries:** existing folders (read-only) plus a managed store for uploads. Initialisation in phases (inventory → checksums → previews), usable right after the inventory and resumable after a restart. File system watcher plus periodic rescan; reachability check for offline folders (for example an unmounted NAS).
- **Designs:** automatic grouping detects project folders regardless of their layout, splits collections of separate motifs and groups loose files by name; packs split by format (`SVG - 140`, `DXF - 140`) become one design per motif. Alternatives per library or folder: same name stem, folder = design, folder with subfolders = design. Each design shows why its files belong together; "Fix grouping" asks what is wrong (files missing, too much in one design, whole folder wrong) and shows the folder's designs before and after a rule change. Merge and split designs, also across libraries; manual assignments survive rescans and can be handed back to automatic grouping.
- **Change detection:** moves and renames via content hash, missing files with a retention period (default 30 days), offline detection.
- **Duplicates:** identical files are found by their content (a checksum), not by their name: two files with different names but the same content are duplicates, a file saved again in another format is not. The duplicates page has two sections, each sorted by duplicated space:
  - *Fully duplicated designs:* every file of the design also exists in other designs, so hiding or deleting the whole design loses nothing ("Hide design", or "Delete design" in the Kramuri storage). Identical designs share one entry.
  - *Identical files in different designs:* designs that share some files but also have files of their own, grouped by the designs involved.

  ![Duplicates page with both sections](screenshots/duplicates.png)

  Merge the designs, ignore the entry (it shows again when the content turns up in another design) or get rid of one copy: in an external library the button is "Hide in Kramuri" – Kramuri adds an ignore pattern for those files and drops them from the index (they stay on disk, "Show in folder" in the dialog takes you there; delete the pattern in the library settings to undo; once you delete the files on disk, the pattern is removed by the next scan); in the managed store the button is "Delete copy" and the files are deleted. Missing files do not count.
- **Ignore patterns** (per library, one per line): without `/` they match file and folder names at any depth (`*.bak`), with `/` they match paths (`archiv/**`); a leading `/` anchors a pattern to the library root (`/old.svg`).
- **Previews and metadata:** SVG (rendered without external resources), images, thumbnails from 3MF, G-code, FreeCAD, CorelDRAW, DWG and Illustrator/EPS, Sure Cuts A Lot cut paths, binary and ASCII DXF, STEP headers, slicer info (print time, filament, layer height). STL/3MF are rendered in the browser; 3D viewer for STL/3MF.
- **Search:** full text over names, tags, file names and folder paths with prefix and substring matching (`fuchs` finds `Weihnachtsfuchs_v2.svg`), typo tolerance, "did you mean", facets and a filter syntax: `kat:laser tag:holz -tag:test fav:ja fuchs`.
- **Organisation:** tags (also for multiple designs at once, rename, merge, optional tags from folder names), favourites, collections with custom order, rename and move files.
- **Upload and export:** single and multiple upload, ZIP import as a design, download of single files and whole designs as ZIP, export of the [DesignManifest](manifest.md).
- **File actions:** each file has one main button – "Open in …" when exactly one of your programs opens its type, otherwise "Open" (default program) when the browser runs on the same machine as Kramuri, otherwise "Download". Everything else (other programs, "Show in folder", download, "Use as cover", reprocess) is in the "⋯" menu next to it. The path is shown relative to its library; hover it for the full path, the copy button copies the full path.
- **Open with:** hand a file to a specific program from the file list. Add the programs under Settings → External programs by choosing the program file – the `.exe` on Windows, the app on a Mac, the program or AppImage on Linux (AppImages need to be executable: `chmod +x`). For LightBurn, FreeCAD, Inkscape, OrcaSlicer, Bambu Studio and PrusaSlicer the name and file types are filled in, and Kramuri suggests the ones it finds (menu entries, AppImages in the usual folders, Program Files, `/Applications`); it never starts a program you have not added. The "⋯" menu of a file only lists programs that open its type; edit the list of file types per program if needed. Kramuri can start programs only when the browser runs on the computer Kramuri runs on, and only there can the list be changed. From another computer, OrcaSlicer (STL, 3MF, OBJ, STEP, AMF) and Bambu Studio (3MF only) still work: they fetch the file through their own link (switchable in the same section).

  ![Settings: external programs](screenshots/programs.png)
- **Backup:** manual and scheduled backups of the database, download of backups ([details](backup.md)).
- **Theming:** all colours, spacing and fonts as design tokens, theme files, editor with live preview, custom CSS ([docs](theming.md)).
- **API for external tools:** token-based import endpoint ([details](api.md)).

## Search filter syntax

| Key | Meaning | Example |
|---|---|---|
| `kat:` / `cat:` | Category (id or name: `cad`, `3d`, `vektor`, `laser`, `gcode`, `bild`, `dokument`) | `kat:laser` |
| `tag:` | Tag; several `tag:` = AND, comma = OR | `tag:holz tag:acryl,glas` |
| `typ:` / `type:` | File type or extension | `typ:lbrn2`, `typ:stp` |
| `lib:` | Library | `lib:"NAS Laser"` |
| `col:` | Collection | `col:"Weihnachten 2024"` |
| `ordner:` / `folder:` | Folder path within the library (prefix, whole folders) | `ordner:Weihnachten/Sterne` |
| `fav:` | Favourite | `fav:ja`, `fav:nein` |
| `status:` | `fehlend` / `missing`, `duplikat` / `duplicate` | `status:missing` |
| `-` | excludes | `-tag:test`, `-kat:bild` |

Examples: `kat:laser tag:holz -tag:test fav:ja fuchs`, `typ:stl tag:petg`, `status:missing`.

## Related documentation

- [Theming](theming.md): colours, fonts, theme files, custom CSS
- [Backup and restore](backup.md)
- [DesignManifest](manifest.md): the export format for designs
- [API for external tools](api.md)
