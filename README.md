# Agritech (AT2) for Horizon

Rust/WASM port of **Agritech (AT2) 4.0.0.4** (`agritechtwo`, MIT License) for **Horizon** (`api = "0.2"`, Minecraft 26.3).

## Features
- **30 Planters** (13 wood variants + 17 terracotta variants): 15-slot automated grower (`0` plant, `1` soil, `2` fertilizer, `3..15` output grid) with soil modifiers, fertilizer boosts, **Cloche Dome** attachment (`1.15×` speed / `1.10×` yield), hoe tilling inside slot `1`, Shift+right-click Cloche removal, and downward auto-export.
- **13 Raised Beds** (13 wood variants): 2-slot grower with real sky/daylight `1.25×` speed bonus and manual fertilizer boost.
- **13 Crates** (13 wood variants): 54-slot vacuum storage collecting nearby item entities (radius `2`, interval `20` ticks), toggleable via Shift+right-click or `/agritech toggle <pos>`.
- **844 growth recipes** (628 crop + 216 tree), **18 soil tags**, **91 soil modifiers**, **8 fertilizers**, and **4 durability-aware farmland crafting recipes** (`agritechtwo:durability_shapeless`).
- **Dynamic GUIs**: live growth progress bars, Cloche/fertilizer indicators, and Crate vacuum status badge.
- **3D world displays**: unsaved `minecraft:item_display` soil, growing crop/sapling, and Cloche Dome overlays above Planters and Raised Beds.
- **Languages**: `en_us`, `ja_jp`, `pt_br`.

## Layout
- `crates/agritech-core/` — Pure Rust domain logic, formulas, generated catalogs, and unit tests.
- `mod/` — Horizon WASM mod (`horizon-mod.toml`, `src/`, `assets/`, `data/`, `icon.png`).
- `scripts/generate_assets_and_catalog.py` — Asset, data, recipe, and catalog generator.

## Commands
- `/agritech info`
- `/agritech recipes`
- `/agritech toggle <pos>`

## Testing
```bash
cargo test --workspace
```

## Building
```bash
cargo-horizon-mod build --wasm
cargo-horizon-mod check target/horizon-mod/agritechtwo.hmod --json
```

## Credits
Original Java mod **Agritech (AT2)** by MisterD Modding (MIT License).
