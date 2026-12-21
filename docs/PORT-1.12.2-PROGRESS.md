# 1.12.2 backport — progress log

Overnight session notes. Everything committed; nothing Mojang-owned committed.

## Working right now (verified)

- **Version layer**: `horizon-core/src/version_spec.rs` — 26.3 (unchanged,
  still default) + 1.12.2 (protocol 340, DataVersion 1343, pack format 3,
  Java 8). `by_id("1.12.2")` selects it. `cargo check -p horizon-core` green.
- **Pins**: `research-lock.json` `minecraft_1_12_2` block — client jar
  `0f275bc1…`, server `886945bf…`, both SHA1-verified from a real launcher
  install at `IRON-OXIDE-PROJECT/.minecraft`.
- **horizon-prepare `--game-version 1.12.2`**: imports the official jar +
  version JSON + assets, fetches the full 33-library set (modern launchers
  keep only their own subset) sha1-verified from Mojang, verifies everything
  against the pins, then stops before the 26.3 exporter pipeline. Run
  end-to-end on-device.
- **Block-state registry**: `data/1.12.2/facts.json` — 5,481 states across
  254 blocks dumped from the real client jar by reflection (properties,
  air/fluid flags, defaults). Loads through Horizon's own
  `BlockRegistry::from_facts_json` (differential test in
  `crates/horizon-world/tests/backport_1_12_2.rs`).
- **Meta map**: `data/1.12.2/meta-map.json` — every block's 16 meta values
  mapped to global state ids (the network's id<<4|meta encoding), rails'
  invalid metas as -1 (vanilla throws there too).
- **Block tags**: `data/1.12.2/block-tags.json` — the three tags the
  renderer's facts pipeline requires, derived from Material
  blocksMovement.
- **Protocol v340** in `crates/horizon-protocol/src/v340.rs`: login/play
  packet set, offline login with compression negotiation, keep-alive echo,
  teleport confirm (0x2F carries a teleport id in 1.12.2!), client settings
  after Join Game (ordering bug found differentially), chunk header parser
  (sections as BE shorts id<<4|meta). 172 tests green including the whole
  existing 26.3 suite.

## Flattening map (the renderer bridge) — complete

`data/1.12.2/flattening.json`: **3,913/3,913 1.12.2 network states mapped to
26.3 block-state ids** (built by `tools/build_flattening_1_12_2.py` from the
reflection dumps + Mojang's own 26.3 data-generator registry, generated
on-device with the pinned server jar under Java 25). The rename table covers
the vanilla flattening (grass→grass_block, golden_rail→powered_rail,
silver→light_gray, syringa→lilac, double plants, smooth→polished stone, ...);
matching is property-based with a strict-then-relaxed pass.

`crates/horizon-protocol/src/v340_world.rs` — the decode bridge: v340 Chunk
Data → per-section arrays of 26.3 `BlockStateId`s. The existing renderer
consumes those unchanged.

## Verified against the official server (on-device)

The pinned server jar runs headless on this device (Java 21, offline mode,
flat world): our Rust client performed a **full working session** — status
ping (exact server JSON), login, Join Game, teleport confirm, 60+ chunks
decoded, keep-alives, chat — with the server log showing a clean session.

## On-device install (launcher downloads from Mojang)

`crates/horizon-client/src/official_install.rs` gains the 1.12.2 (beta)
install path: pins from `research-lock.json` `minecraft_1_12_2`, Mojang
catalog lookup for 1.12.2, the version's own asset index (id "1.12") and
objects, and **engine tables embedded from `data/1.12.2/`** (facts.json,
block-tags.json, meta-map.json — dumped from the official client jar; no
Mojang files are bundled). Textures and sounds download from Mojang's
servers on-device, exactly like the shipped generation. `ready_1_12_2()`
reports completion; the launcher wiring is next.

## Next (in order)

1. Wire the v340 connection into the launcher's play flow behind
   `VersionSpec` (launcher shows 26.3 + 1.12.2 (beta) side by side).
2. Decode received chunks into `horizon-world` sections via `meta-map.json`
   and feed the existing renderer (no renderer changes needed).
3. Vanilla-style main menu page (Singleplayer/Multiplayer/Options) in the
   launcher UI using the existing theme.
4. 1.12.2 texture atlas from the version's own `assets/` (pack format 3).
5. Encryption (online mode) — RSA + AES/CFB8, later.
6. Entity metadata subset the client actually renders.

## Reference installs

* Game files: `IRON-OXIDE-PROJECT/.minecraft/versions/1.12.2/`
  (client `0f275bc1…`), `assets/` (pack format 3), `libraries/`.
* Official test server: `~/mc122/testserver/server.jar`
  (`886945bf…`), restart with
  `cd ~/mc122/testserver && setsid nohup java -jar server.jar nogui > server.log 2>&1 &`
* Scratch proven dumper: `~/mc122/testserver/DumpStates.java`,
  `DumpBlocks.java`, `DifferentialCrafting.java`.
