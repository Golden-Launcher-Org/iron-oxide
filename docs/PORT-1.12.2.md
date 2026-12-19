# Porting Horizon to Minecraft 1.12.2 (beta)

Goal: **1.12.2 appears as a second selectable version next to 26.3** — same
launcher, same renderer, same app. 26.3 stays the shipped default; nothing
regresses.

Status legend: ✅ done · 🔶 started · ❌ not started

| Step | Status | Files |
|---|---|---|
| Version table (both generations, 26.3 unchanged) | ✅ | `crates/horizon-core/src/version_spec.rs` |
| 1.12.2 jar/server pins in `research-lock.json` | ✅ | verified against a launcher install (`IRON-OXIDE-PROJECT/.minecraft`), sha1s `0f275bc1…` (client), `886945bf…` (server) |
| `horizon-prepare --version 1.12.2` import (jar, assets, libraries from a launcher dir) | ❌ | `crates/horizon-prepare/src/{main.rs,files.rs,java.rs}` — 1.12.2 needs `jre-legacy` (Java 8) handling |
| World codec: 1.12 Anvil (id+meta shorts, region `lvl`→`.mca` v1 format) | ❌ | `crates/horizon-world/src/{chunk.rs,chunk_status.rs}` — 26.3 paletted codec stays; codec selected by `VersionSpec` |
| Protocol: 1.12.2 packet set (340) — login, play, chunks | ❌ | `crates/horizon-protocol/src/packets/*` — keep 26.3 packets; add `v340` module (login/play ids differ: Join Game 0x23, Chunk Data 0x20, …) |
| Registry/data export for 1.12.2 (block ids+metas, recipes) | ❌ | `crates/horizon-prepare/src/exporters.rs` — 1.12.2 has no data generator; use reflection dumps (proven technique) |
| Launcher: version picker shows 26.3 + 1.12.2 (beta) | 🔶 | `crates/horizon-client/src/android/launcher_pages.rs` (all "Minecraft 26.3" strings/flow branch per `VersionSpec`) |
| Renderer | ✅ no changes | version-agnostic once world data is decoded; textures come from the version's own `assets/` (1.12 resource pack format 3) |

## Rules

- 26.3 must keep building and passing its harnesses; every 1.12.2 branch is
  gated on `VersionSpec` (no `cfg` feature flags for game versions).
- Differential verification per subsystem, as everywhere in Horizon:
  protocol packets against the real 1.12.2 server jar (pinned
  `886945bf…`), world data against real 1.12.2 saves, registries against
  reflection dumps of the real client jar (`0f275bc1…`).
- Mojang files stay uncommitted; pins live in `research-lock.json`.

## Verification assets already proven

* 1.12.2 status ping + offline login + Join Game + 60+ chunks + keep-alive
  session against the official server jar, implemented in Rust elsewhere
  (`mc122` scratch project) — the same flow ports into `horizon-protocol`.
* Reflection dump pipeline for blocks/items/recipes from the real client jar.
* 22-case differential crafting corpus captured from the real jar.
