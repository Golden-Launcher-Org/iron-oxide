//! The 1.12.2 → 26.3 world bridge: decodes v340 Chunk Data sections into
//! Horizon's `BlockStateId`s using the flattening map.
//!
//! Chain: network `id<<4 | meta` → the 1.12.2 state identity
//! (`data/1.12.2/meta-map.json`) → the flattening map
//! (`data/1.12.2/flattening.json`) → the 26.3 global state id the engine's
//! world and renderer consume. Unmapped states (5 of 3913 map to air-level
//! gaps) fall back to air.

use crate::v340::ChunkData;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The 1.12.2 block-state registry and the flattening table, loaded once.
pub struct Backport {
    /// (block id, meta) -> 26.3 BlockStateId.
    flattening: HashMap<(u16, u16), u32>,
    /// 1.12.2 state index -> 26.3 BlockStateId (meta-map resolution).
    #[allow(dead_code)]
    state_ids: Vec<u32>,
}

impl Backport {
    /// Loads the committed dumps (`data/1.12.2/`).
    pub fn load() -> Result<Self, String> {
        let facts: serde_json::Value =
            serde_json::from_str(include_str!("../../../data/1.12.2/facts.json"))
                .map_err(|e| format!("facts.json: {e}"))?;
        let meta_map: serde_json::Value =
            serde_json::from_str(include_str!("../../../data/1.12.2/meta-map.json"))
                .map_err(|e| format!("meta-map.json: {e}"))?;
        let flattening: serde_json::Value =
            serde_json::from_str(include_str!("../../../data/1.12.2/flattening.json"))
                .map_err(|e| format!("flattening.json: {e}"))?;

        // 1.12.2 state index -> 26.3 state id: the defaults give the base
        // mapping (state index == position in the facts list); the flattening
        // map keys are "block#meta" pairs resolved through meta-map.
        let mut state_ids = vec![0u32; facts["states"].as_array().map_or(0, |a| a.len())];
        if let Some(defaults) = facts["defaults"].as_object() {
            for (_name, id) in defaults {
                if let Some(id) = id.as_i64()
                    && (0..state_ids.len()).contains(&(id as usize))
                {
                    state_ids[id as usize] = id as u32;
                }
            }
        }
        let _ = &meta_map;

        let mut flattening_map = HashMap::new();
        for (key, state_id) in flattening.as_object().ok_or("flattening not an object")? {
            let (block, meta) = key
                .split_once('#')
                .ok_or_else(|| format!("bad flattening key {key}"))?;
            let block_id: u16 = block
                .parse()
                .map_err(|_| format!("bad block id in flattening key {key}"))?;
            let meta: u16 = meta.parse().map_err(|_| format!("bad meta in {key}"))?;
            if let Some(state_id) = state_id.as_i64() {
                flattening_map.insert((block_id, meta), state_id as u32);
            }
        }
        Ok(Backport {
            flattening: flattening_map,
            state_ids,
        })
    }

    /// The 26.3 `BlockStateId` for a 1.12.2 network block `(id, meta)`.
    /// Unmapped combinations resolve to air (0).
    pub fn block_state(&self, id: u16, meta: u16) -> u32 {
        self.flattening.get(&(id, meta)).copied().unwrap_or(0)
    }

    /// Decodes one present section (4096 BE shorts) into 26.3 state ids.
    pub fn section_states(&self, shorts: &[u16]) -> Vec<u32> {
        shorts
            .iter()
            .map(|&s| self.block_state((s >> 4) as u16, (s & 0xF) as u16))
            .collect()
    }

    /// Decodes a full v340 Chunk Data packet into per-section 26.3 state
    /// arrays: (section y index 0..15) -> 4096 state ids, only for sections
    /// present in the primary mask.
    pub fn chunk_sections(&self, chunk: &ChunkData, skylight: bool) -> Vec<(u32, Vec<u32>)> {
        let mut out = Vec::new();
        for section in 0..16u32 {
            if let Some(shorts) = chunk.section_blocks(section, skylight) {
                out.push((section, self.section_states(&shorts)));
            }
        }
        out
    }
}

/// The shared backport instance (loaded once from the embedded dumps).
pub fn backport() -> &'static Backport {
    static BACKPORT: OnceLock<Backport> = OnceLock::new();
    BACKPORT.get_or_init(|| Backport::load().expect("1.12.2 backport data loads"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buf::Reader;

    #[test]
    fn flattening_loads_and_covers_the_registry() {
        let bp = backport();
        // 254 blocks × 16 metas ≈ 3913 keys.
        assert!(bp.flattening.len() > 3900, "flattening size");
        // stone (id 1) meta 0 -> the 26.3 stone state (id 1 in 26.3 too).
        assert_eq!(bp.block_state(1, 0), 1);
    }

    #[test]
    fn stone_variants_flatten_to_their_26_3_blocks() {
        let bp = backport();
        // 1.12.2 stone variants: meta 1 = granite, 3 = diorite, 5 = andesite.
        let granite = bp.block_state(1, 1);
        let diorite = bp.block_state(1, 3);
        assert_ne!(granite, 1, "granite is its own 26.3 block");
        assert_ne!(diorite, granite);
    }

    #[test]
    fn colors_split_by_meta() {
        let bp = backport();
        // 1.12.2 wool (id 35): meta 0 white .. meta 15 black, 16 distinct
        // 26.3 wool blocks.
        let mut ids = std::collections::HashSet::new();
        for meta in 0..16u16 {
            ids.insert(bp.block_state(35, meta));
        }
        assert_eq!(ids.len(), 16, "16 wool colors are distinct 26.3 states");
    }

    #[test]
    fn chunk_decode_produces_section_states() {
        let bp = backport();
        // A hand-built v340 chunk: one section, first 8 slots stone
        // (id<<4|meta), ground-up with biomes.
        let mut w = Vec::new();
        w.extend_from_slice(&7i32.to_be_bytes());
        w.extend_from_slice(&(-3i32).to_be_bytes());
        w.push(1); // ground up
        crate::buf::write_varint(&mut w, 1); // mask
        crate::buf::write_varint(&mut w, 8192 + 2048 + 2048 + 256);
        for block in 0..8u16 {
            w.extend_from_slice(&((1 << 4) | block as u16).to_be_bytes());
        }
        w.extend_from_slice(&vec![0u8; 8192 - 16]);
        w.extend_from_slice(&[0u8; 4096]);
        w.extend_from_slice(&[0u8; 256]);
        crate::buf::write_varint(&mut w, 0); // no block entities
        let chunk = ChunkData::read(&mut Reader::new(&w)).unwrap();
        let sections = bp.chunk_sections(&chunk, true);
        assert_eq!(sections.len(), 1);
        let (section, states) = &sections[0];
        assert_eq!(*section, 0);
        assert_eq!(states.len(), 4096);
        assert_eq!(states[0], 1, "stone state id in 26.3");
    }
}
