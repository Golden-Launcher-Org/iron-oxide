#!/usr/bin/env python3
"""Builds data/1.12.2/flattening.json: the map from every Minecraft 1.12.2
network block state (id, meta) to its Minecraft 26.3 block-state id, so the
1.12.2 client protocol can feed Horizon's 26.3 world and renderer.

Inputs (all committed):
  data/1.12.2/facts.json       1.12.2 states (dumped from the official client jar)
  data/1.12.2/meta-map.json    per block: meta (0..15) -> 1.12.2 state index
  data/1.12.2/26.3/blocks.json Mojang's 26.3 data-generator report
                               (block -> properties + states with global ids)

Matching tiers, per 1.12.2 state (name + properties):
  1. the 26.3 block of the same name whose properties agree
  2. known 1.12 -> 1.13/26.3 renames (the vanilla flattening table)
  3. property-derived splits: the 26.3 block named after the 1.12 property
     value ("planks" variant=oak -> "oak_planks"), then base_variant /
     variant_base patterns
Unmapped entries are reported; they need hand mapping.

Usage: tools/build_flattening_1_12_2.py
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "data" / "1.12.2"

# 1.12.2 name -> 26.3 name (the vanilla flattening renames; the property
# values travel unchanged). Only names that actually renamed are listed.
RENAMES = {
    "grass": "grass_block",
    "double_grass": "tall_grass",
    "paeonia": "peony",
    "double_fern": "large_fern",
    "double_rose": "peony",
    "paeonia": "peony",
    "flowing_water": "water",
    "flowing_lava": "lava",
    "golden_rail": "powered_rail",
    "silver_shulker_box": "light_gray_shulker_box",
    "silver_glazed_terracotta": "light_gray_glazed_terracotta",
    "tallgrass": "short_grass",
    "deadbush": "dead_bush",
    "stonebrick": "stone_bricks",
    "melon_block": "melon",
    "lit_pumpkin": "jack_o_lantern",
    "purpur_double_slab": "purpur_slab",
    "log2": "log",
    "leaves2": "leaves",
    "stained_hardened_clay": "terracotta",
    "web": "cobweb",
    "hardened_clay": "terracotta",
    "brick_block": "bricks",
    "snow_layer": "snow",
    "snow": "snow_block",
    "mob_spawner": "spawner",
    "noteblock": "note_block",
    "musical": "jukebox",
    "double_wooden_slab": "oak_slab",
    "wooden_slab": "oak_slab",
    "double_stone_slab": "stone_slab",
    "double_stone_slab2": "red_sandstone_slab",
    "piston_extension": "moving_piston",
    "portal": "nether_portal",
    "fence": "oak_fence",
    "trapdoor": "oak_trapdoor",
    "fence_gate": "oak_fence_gate",
    "wooden_door": "oak_door",
    "wooden_pressure_plate": "oak_pressure_plate",
    "wooden_button": "oak_button",
    "wooden_stairs": "oak_stairs",
    "red_flower": "poppy",
    "yellow_flower": "dandelion",
    "waterlily": "lily_pad",
    "quartz_ore": "nether_quartz_ore",
    "magma": "magma_block",
    "nether_brick": "nether_bricks",
    "nether_brick_fence": "nether_brick_fence",
    "red_nether_brick": "red_nether_bricks",
    "end_bricks": "end_stone_bricks",
    "grass_path": "dirt_path",
    "reeds": "sugar_cane",
    "slime": "slime_block",
    "lit_furnace": "furnace",
    "lit_redstone_lamp": "redstone_lamp",
    "lit_redstone_ore": "redstone_ore",
    "unlit_redstone_torch": "redstone_torch",
    "unpowered_repeater": "repeater",
    "powered_repeater": "repeater",
    "unpowered_comparator": "comparator",
    "powered_comparator": "comparator",
    "daylight_detector_inverted": "daylight_detector",
    "standing_sign": "oak_sign",
    "wall_sign": "oak_wall_sign",
    "standing_banner": "white_banner",
    "wall_banner": "white_wall_banner",
    "skull": "skeleton_skull",
    "bed": "red_bed",
    "monster_egg": "infested_stone",
}

# Forced properties for split pairs that 26.3 merged into one block with a
# state property (1.12.2 split lit/unpowered into separate block ids).
FORCED_PROPS = {
    "lit_furnace": {"lit": "true"},
    "lit_redstone_lamp": {"lit": "true"},
    "lit_redstone_ore": {"lit": "true"},
    "unlit_redstone_torch": {},
    "unpowered_repeater": {"powered": "false"},
    "powered_repeater": {"powered": "true"},
    "unpowered_comparator": {"powered": "false"},
    "powered_comparator": {"powered": "true"},
    "daylight_detector_inverted": {"inverted": "true"},
    "double_wooden_slab": {"type": "double"},
    "double_stone_slab": {"type": "double"},
    "double_stone_slab2": {"type": "double"},
    "purpur_double_slab": {"type": "double"},
    "piston_extension": {"type": "normal"},
}

# 1.12.2 color value -> 26.3 color value (silver became light_gray).
VALUE_RENAMES = {
    "double_plant": "",
    "silver": "light_gray",
    "syringa": "lilac",
    "double_rose": "peony",
    "double_fern": "large_fern",
    "double_grass": "tall_grass",
    "paeonia": "peony",
}

# The RENAMES entries whose 26.3 name must NOT also be tried as the plain
# 1.12.2 name (the plain name exists in 26.3 as a different block or not at
# all) — handled by removing the entry from RENAMES lookup when a variant
# rule applies. Implemented via the candidates ordering above.


def main() -> None:
    facts = json.loads((DATA / "facts.json").read_text())
    meta_map = json.loads((DATA / "meta-map.json").read_text())
    modern = json.loads((DATA / "26.3" / "blocks.json").read_text())

    # 26.3 lookup tables.
    by_name: dict[str, dict] = {}
    for name, block in modern.items():
        by_name[name.removeprefix("minecraft:")] = block

    # 1.12.2 states: index -> (name, properties).
    states: list[tuple[str, dict[str, str]]] = []
    for row in facts["states"]:
        state = row[4]
        props = state.get("properties", {}) or {}
        name = state["id"].removeprefix("minecraft:")
        states.append((name, props))

    # Candidate (26.3 block name, remaining properties) pairs for a 1.12.2
    # block name + state properties.
    def candidates(name: str, props: dict[str, str]) -> list[tuple[str, dict[str, str]]]:
        out: list[tuple[str, dict[str, str]]] = []
        seen: set[tuple[str, tuple[tuple[str, str], ...]]] = set()

        def add(candidate: str, remaining: dict[str, str]) -> None:
            key = (candidate, tuple(sorted(remaining.items())))
            if candidate in by_name and key not in seen:
                seen.add(key)
                out.append((candidate, remaining))

        renamed = RENAMES.get(name, name)
        # Property-derived splits first: the variant (or color) value
        # combines with the base name, and the splitting property is then
        # carried by the 26.3 block name (granite, oak_planks, red_wool...).
        for key in ("variant", "color", "type", "half"):
            value = props.get(key)
            if not value:
                continue
            remaining = {k: v for k, v in props.items() if k != key}
            values = [value, VALUE_RENAMES.get(value, value)]
            if value.startswith("smooth_"):
                values.append("polished_" + value[len("smooth_"):])
            for v in values:
                for pattern in (f"{v}_{renamed}", f"{renamed}_{v}", v, f"{v}_{name}", f"{name}_{v}"):
                    add(pattern, remaining)
        # The plain 1.12.2 name last: it only wins when no split applies.
        add(name, props)
        add(renamed, props)
        return out

    def best_state(
        candidates: list[tuple[str, dict[str, str]]],
    ) -> tuple[int, dict[str, str]] | None:
        # Strict pass first: every 1.12.2 property that survives into a 26.3
        # state must agree. The relaxed pass only accepts states when the
        # candidate carries NO properties that 26.3 kept (26.3 renamed or
        # removed some, e.g. snowy) — never a plain no-overlap match, which
        # would wrongly prefer the base block over its split variants.
        for require_overlap in (True, False):
            for name, props in candidates:
                block = by_name.get(name)
                if not block:
                    continue
                best, best_score = None, -1
                for state in block["states"]:
                    sp = state.get("properties", {}) or {}
                    shared = [k for k in props if k in sp]
                    if not props:
                        # Property-less 1.12.2 state: the plainest 26.3 state.
                        count = len(sp)
                        if best is None or count < best_score:
                            best, best_score = state, count
                        continue
                    if not shared:
                        continue
                    score = sum(1 for k in shared if props[k] == sp[k])
                    keys_match = score == len(shared)
                    if (keys_match or not require_overlap) and score > best_score:
                        best, best_score = state, score
                if best is not None:
                    return best
        return None

    flattening: dict[str, object] = {}
    unmapped: list[str] = []
    total = 0
    mapped = 0
    approximated_count = 0
    # The numeric block id per 1.12.2 name (blocks.csv, dumped from the jar).
    block_ids: dict[str, int] = {}
    for row in (DATA / "blocks.csv").read_text().splitlines()[1:]:
        parts = row.split(",")
        if len(parts) >= 2:
            block_ids[parts[1]] = int(parts[0])

    for block_name, meta_list in meta_map.items():
        base = block_name.removeprefix("minecraft:")
        block_id = block_ids.get(base)
        if block_id is None:
            continue
        forced = FORCED_PROPS.get(base, {})
        per_meta = {}
        for meta, state_index in enumerate(meta_list):
            if state_index is None or state_index < 0:
                per_meta[str(meta)] = None
                continue
            name, props = states[state_index]
            props = {**props, **forced}
            total += 1
            chosen = best_state(candidates(base, props))
            approximated = False
            if chosen is None:
                # Approximate: the plainest (default) state of the first
                # candidate 26.3 block. Exotic 1.12.2 states (rail curves,
                # piston extensions) render as their block's default.
                for name, _props in candidates(base, props):
                    block = by_name.get(name)
                    if block and block["states"]:
                        chosen = min(
                            block["states"],
                            key=lambda s: len(s.get("properties", {}) or {}),
                        )
                        approximated = True
                        break
            if chosen is None:
                unmapped.append(f"{block_name} meta {meta} ({name})")
            else:
                mapped += 1
                if approximated:
                    approximated_count += 1
                per_meta[str(meta)] = chosen["id"]
            if str(meta) in per_meta:
                flattening[f"{block_id}#{meta}"] = per_meta[str(meta)]
    (DATA / "flattening.json").write_text(json.dumps(flattening, indent=1))
    (DATA / "flattening-unmapped.txt").write_text("\n".join(unmapped))
    print(f"mapped {mapped}/{total} states ({100 * mapped // max(total, 1)}%), {approximated_count} approximated, {len(unmapped)} unmapped")


if __name__ == "__main__":
    main()
