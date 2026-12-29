#!/usr/bin/env python3
"""Remove all copied Mojang block textures and rewrite block models to reference vanilla minecraft:block/* textures."""

import json
import shutil
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "mod" / "assets" / "agritechtwo"
MODELS_DIR = ASSETS / "models" / "block"
TEX_BLOCK_DIR = ASSETS / "textures" / "block"

WOOD_MAP = {
    "acacia": ("minecraft:block/acacia_planks", "minecraft:block/acacia_log", "minecraft:block/stripped_acacia_log"),
    "bamboo": ("minecraft:block/bamboo_planks", "minecraft:block/bamboo_block", "minecraft:block/stripped_bamboo_block"),
    "birch": ("minecraft:block/birch_planks", "minecraft:block/birch_log", "minecraft:block/stripped_birch_log"),
    "cherry": ("minecraft:block/cherry_planks", "minecraft:block/cherry_log", "minecraft:block/stripped_cherry_log"),
    "crimson": ("minecraft:block/crimson_planks", "minecraft:block/crimson_stem", "minecraft:block/stripped_crimson_stem"),
    "dark_oak": ("minecraft:block/dark_oak_planks", "minecraft:block/dark_oak_log", "minecraft:block/stripped_dark_oak_log"),
    "jungle": ("minecraft:block/jungle_planks", "minecraft:block/jungle_log", "minecraft:block/stripped_jungle_log"),
    "mangrove": ("minecraft:block/mangrove_planks", "minecraft:block/mangrove_log", "minecraft:block/stripped_mangrove_log"),
    "oak": ("minecraft:block/oak_planks", "minecraft:block/oak_log", "minecraft:block/stripped_oak_log"),
    "pale_oak": ("minecraft:block/pale_oak_planks", "minecraft:block/pale_oak_log", "minecraft:block/stripped_pale_oak_log"),
    "poplar": ("minecraft:block/birch_planks", "minecraft:block/birch_log", "minecraft:block/stripped_birch_log"),
    "spruce": ("minecraft:block/spruce_planks", "minecraft:block/spruce_log", "minecraft:block/stripped_spruce_log"),
    "warped": ("minecraft:block/warped_planks", "minecraft:block/warped_stem", "minecraft:block/stripped_warped_stem"),
}


def compute_face_uv(face: str, f, t):
    x1, y1, z1 = f
    x2, y2, z2 = t
    if face in ("north", "south"):
        return [x1, 16 - y2, x2, 16 - y1]
    if face in ("east", "west"):
        return [z1, 16 - y2, z2, 16 - y1]
    if face == "up":
        return [x1, z1, x2, z2]
    # down
    return [x1, 16 - z2, x2, 16 - z1]


def rewrite_model(path: Path) -> bool:
    stem = path.stem
    data = json.loads(path.read_text(encoding="utf-8"))
    if "elements" not in data:
        return False

    if stem.endswith("_terracotta_planter") or stem == "terracotta_planter":
        tc = "minecraft:block/terracotta" if stem == "terracotta_planter" else f"minecraft:block/{stem.removesuffix('_planter')}"
        data["textures"] = {
            "0": "minecraft:block/hopper_outside",
            "1": tc,
            "2": "minecraft:block/terracotta",
            "particle": tc,
        }
        tex_for = lambda old_key: old_key
    elif stem.endswith("_planter"):
        wood = stem.removesuffix("_planter")
        planks, log, _ = WOOD_MAP[wood]
        data["textures"] = {
            "1": planks,
            "2": log,
            "5": "minecraft:block/hopper_outside",
            "particle": planks,
        }
        tex_for = lambda old_key: old_key
    elif stem.endswith("_raised_bed"):
        wood = stem.removesuffix("_raised_bed")
        planks, _, stripped = WOOD_MAP[wood]
        data["textures"] = {
            "0": planks,
            "1": stripped,
            "particle": planks,
        }
        tex_for = lambda old_key: old_key
    elif stem.endswith("_crate"):
        wood = stem.removesuffix("_crate")
        planks, _, stripped = WOOD_MAP[wood]
        data["textures"] = {
            "0": planks,
            "1": planks,
            "2": stripped,
            "particle": planks,
        }
        tex_for = lambda old_key: old_key
    else:
        return False

    data.pop("texture_size", None)

    for el in data["elements"]:
        f = el["from"]
        t = el["to"]
        for face, fdata in el.get("faces", {}).items():
            fdata["uv"] = compute_face_uv(face, f, t)
            fdata["texture"] = tex_for(fdata["texture"])

    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    return True


def main():
    removed = 0
    if TEX_BLOCK_DIR.exists():
        removed = sum(1 for p in TEX_BLOCK_DIR.rglob("*") if p.is_file())
        shutil.rmtree(TEX_BLOCK_DIR)

    rewritten = 0
    for p in sorted(MODELS_DIR.glob("*.json")):
        if rewrite_model(p):
            rewritten += 1

    # Verify zero agritechtwo:block/ texture references remain in models/block
    bad = []
    for p in sorted(MODELS_DIR.glob("*.json")):
        txt = p.read_text(encoding="utf-8")
        if "agritechtwo:block/" in txt:
            bad.append(p.name)

    print(f"Removed {removed} files from textures/block/, rewrote {rewritten} block models, remaining custom refs: {len(bad)}")
    if bad:
        print("BAD:", bad)
        raise SystemExit(1)


if __name__ == "__main__":
    main()
