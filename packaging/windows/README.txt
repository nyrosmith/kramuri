Kramuri for Windows
===================

Getting started
---------------
1. Copy the whole folder to a place where you have write access
   (for example C:\Users\<Name>\Kramuri). Do not start it directly from a USB stick.
2. Double-click kramuri.exe.
   - Windows SmartScreen may report "Unknown publisher":
     "More info" -> "Run anyway".
   - If the Windows Firewall asks for network access, "Cancel" is enough
     as long as only this PC uses Kramuri.
3. The browser opens with Kramuri. If it does not, open the address shown
   in the black window (for example http://localhost:8080) in your browser.
4. Under "Libraries" -> "Add library", choose your folder with laser,
   3D printing and CAD files. Kramuri only reads it and never changes
   anything there.

The black window must stay open while you use Kramuri.
To quit: close the window or press Ctrl+C in it.

Changing the port
-----------------
If port 8080 is taken, Kramuri automatically uses the next free one
(the address is shown in the window). To use a fixed port:
  - rename kramuri.toml.example to kramuri.toml and enter the port under
    "bind" (remove the # at the start of the line), or
  - in a command prompt: kramuri.exe --port 9000
All options: kramuri.exe --help

Data
----
Everything Kramuri stores is in the folder "data" next to kramuri.exe
(database, previews, uploaded files). Tags, collections and assignments
are in the database: Settings -> Backup -> "Back up now" (or automatically,
for example daily to your NAS).
To restore: quit Kramuri, put the backup in place as data\kramuri.db,
start Kramuri.

Previews and uploads on a NAS
-----------------------------
Previews and uploaded files can take a lot of space and can be moved to a
NAS under Settings -> Storage (or in kramuri.toml: preview_dir, upload_dir).
The database stays in the folder "data" on this PC - a database on a
network share can get corrupted. When switching, copy the contents of the
previous folders (data\previews, data\managed) into the new ones.

Reporting problems
------------------
Settings -> Maintenance -> "Download diagnostics package" creates a ZIP with
the logs of the last few days and the state of Kramuri. Please attach this
ZIP to your bug report. The logs are also in data\logs.

Updating
--------
Kramuri checks GitHub once a day for new versions (Settings -> Updates; it
can be switched off there). When one is available, the sidebar shows a
notice with the release notes; "Update now" backs up the database, downloads
and verifies the new version and restarts Kramuri. The previous program is
kept as kramuri.exe.old until the next start: if the new version does not
start, delete kramuri.exe and rename kramuri.exe.old to kramuri.exe.

To update by hand:
1. Quit Kramuri (close the black window).
2. Extract the new ZIP to the same place as the old one so that the folder
   "Kramuri" is overwritten ("Replace the files"). The folder "data" and
   your own kramuri.toml are kept; shortcuts to kramuri.exe keep working.
3. Start kramuri.exe. The version is shown at the bottom of the sidebar.

Upgrading from versions up to 0.3.0 (folder "kramuri-0.x.y-windows-x64"):
move the folder "data" (and kramuri.toml, if any) from the old folder into
the new folder "Kramuri" once, then delete the old folder.
