# Soulash 2 Companion

Current version: **v0.1.0 (early alpha)**

Soulash 2 Companion is a local, read-only desktop helper for Soulash 2. It answers a practical question:

> “I want to craft this item. Which known NPC might be able to craft it, and where did my save last place them?”

It is not a cheat tool. It does not reveal the full world, scan game memory, edit saves, unlock hidden NPCs, or show strangers your character has never learned about. The app only works from data already present in your save, and its crafting results are limited to known NPCs found in that save.

## How to use the app

1. Open `Soulash2Companion.exe`.
2. Choose your Soulash 2 installation folder.
3. Choose your save folder.
4. Press `Index`.
5. Search for an item, for example `Bastard Sword`, `Bone Brooch`, or `Scale Armor`.

The first `Index` creates the local databases used by the app:

- A static database for game/core/mod data.
- A save database for known NPCs, skills, crafting clues, and last known location clues.

These databases are stored in the app’s own local data folder, not inside Soulash 2.

## Main buttons

### Index

`Index` rebuilds everything needed for the app:

- Reads the selected Soulash 2 installation.
- Indexes core data and candidate mods.
- Takes a safe temporary snapshot of the selected save.
- Indexes known NPCs from that snapshot.
- Recalculates crafting candidates.

Use this after changing the installation path, changing mods, changing save, or after a new app build that changes indexing rules.

### Sync save

`Sync save` updates only the selected save data. It does not reindex core or mods.

Use this after playing for a while if your NPC knowledge, NPC locations, or crafting knowledge changed. It is intentionally manual because Soulash 2 can save frequently, and reindexing on every autosave would be noisy and wasteful.

### Catalog

`Catalog` shows craftable items that currently have at least one actionable known NPC candidate in your indexed save.

The catalog is sorted by required skill level from highest to lowest, so harder recipes appear first. Items that no known NPC can currently craft should not appear in the available catalog.

### Saves

`Saves` lists candidate save folders near the selected save path. It helps you pick the right save folder without manually browsing too much.

### Diagnostics

`Diagnostics` shows conservative evidence and blockers used by the resolver. It is mainly useful when a result looks suspicious or when we are improving the parser.

### Paths

`Paths` clears saved installation/save paths from local app storage. Use it if you want to remove personal paths from the app config or prepare the app for another machine.

## Reading results

The app is conservative on purpose. A result can be shown as:

- A strong candidate because the NPC is known, has the right crafter data, knows the recipe milestone, and has enough skill.
- A possible candidate when the app has enough skill evidence but still cannot prove every rule.
- Rejected when the NPC is known but lacks the role, recipe knowledge, skill level, or other required evidence.

Location labels are also conservative:

- `with current coordinates`: best available location clue from the save.
- `Knowledge town`: location resolved from the game’s Knowledge/faction data.
- `stale zone`: the save remembers the region, but coordinates are sentinel/old values.
- `no save position`: the NPC is known, but the indexed entity has no usable `Position`.

If a location is stale or missing, treat it as a clue, not an exact destination.

## Privacy and safety

Soulash 2 Companion is designed to be read-only:

- It does not write to the Soulash 2 installation.
- It does not write to mods.
- It does not write to saves.
- It does not read process memory.
- It does not execute mod content.
- It does not upload telemetry or save data.
- It snapshots saves to a temporary folder before parsing them.

## Portable Windows build

The portable app folder contains:

- `Soulash2Companion.exe`: the desktop app.
- `soulash-inspect.exe`: CLI diagnostics helper.
- `WebView2Loader.dll`: Tauri/WebView helper.
- `libunwind.dll`: runtime dependency.
- `README.txt` and `SHA256SUMS.txt`.

To use a compiled portable build:

1. Copy the whole portable folder to Windows.
2. Run `Soulash2Companion.exe`.
3. If Windows asks for WebView2, install Microsoft Edge WebView2 Runtime.
4. Select the game and save folders in the app.
5. Press `Index`.

## Build from WSL/Linux for Windows

The preferred Windows build flow does not require installing Rust or Node on Windows. Build from WSL/Linux with LLVM-MinGW:

```bash
LLVM_MINGW_DIR=/tmp/llvm-mingw ./scripts/build-windows-portable.sh
```

The script generates:

- `artifacts/windows-phase0/`: portable CLI inspection bundle.
- `artifacts/windows-app/`: portable desktop app folder.
- `artifacts/Soulash2Companion-Windows-Portable.zip`: zipped portable app.

## Development

Main requirements:

- Rust stable.
- Node.js/npm.

Useful checks:

```bash
cargo fmt -- --check
cargo check --locked
cargo test --locked
npm run build
```

Run the web UI in browser/dev mode:

```bash
npm run dev
```

Run the Tauri app in development:

```bash
npm run tauri dev
```

Final UI, DPI, file dialogs, window behavior, and Windows paths should be validated on Windows.

## CLI examples

The desktop app is the normal user interface, but the project also includes `soulash-inspect` for diagnostics and development.

```powershell
soulash-inspect discover-installation --json
soulash-inspect discover-save-roots --json --anonymize

soulash-inspect index-core `
  --game-path "C:\Program Files (x86)\Steam\steamapps\common\Soulash 2" `
  --database ".\local-data\static-index.sqlite" `
  --include-mod-candidates `
  --json

soulash-inspect index-save "C:\path\to\saves\save-folder" `
  --database ".\local-data\save-index.sqlite" `
  --json

soulash-inspect who-can-craft "Bastard Sword" `
  --static-database ".\local-data\static-index.sqlite" `
  --save-database ".\local-data\save-index.sqlite" `
  --only-actionable `
  --json
```

`inspect-save`, `find-known-npcs`, `index-save`, and `export-schema` create a validated temporary snapshot before reading save data.

## Project layout

- `soulash-inspect`: Rust CLI for inspection, indexing, diagnostics, and queries.
- `src/`: Rust library shared by CLI and Tauri.
- `src-tauri/`: Tauri 2 desktop backend.
- `src-ui/`: React + TypeScript frontend.
- `scripts/`: portable build scripts.

## Known limitations

- Automatic save watching is not implemented yet.
- Final mod priority and merge rules are still not fully confirmed.
- Some crafting restrictions may still be conservative until race, profession, death state, and exact `Crafter`/`Producer` semantics are fully validated.
- The final installer, rotating logs, and exportable diagnostics belong to a later packaging phase.
