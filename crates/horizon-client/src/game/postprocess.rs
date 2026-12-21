//! LevelChunk.postProcessGeneration: positions that worldgen marked for
//! postprocessing (aquifer fluids next to open air, features' shape-dependent
//! blocks) are updated once the chunk is live, which starts cave waterfalls
//! and lava falls, raises bubble columns over magma and soul sand and fixes
//! block shapes against their neighbours.
use super::Game;
use horizon_client::{Result, blocks::Fluid};
use horizon_core::position::BlockPos;
use std::sync::Arc;

/// Block.UPDATE_INVISIBLE | UPDATE_KNOWN_SHAPE | UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS.
const POSTPROCESS_FLAGS: i32 = 276;

/// Cap chunks post-processed per tick so rapid chunk exploration on Android
/// spreads fluid/neighbour updates across ticks instead of stalling one tick.
const MAX_POSTPROCESS_CHUNKS_PER_TICK: usize = 4;

impl Game<'_> {
    pub(super) fn postprocess_chunks(&mut self) -> Result<()> {
        let mut ready = [(0i32, 0i32); MAX_POSTPROCESS_CHUNKS_PER_TICK];
        let mut ready_len = 0usize;
        for (&(x, z), c) in &self.world.chunks {
            if c.lit
                && !c.postprocess.is_empty()
                && (-1..=1)
                    .all(|dz| (-1..=1).all(|dx| self.world.chunks.contains_key(&(x + dx, z + dz))))
            {
                ready[ready_len] = (x, z);
                ready_len += 1;
                if ready_len == MAX_POSTPROCESS_CHUNKS_PER_TICK {
                    break;
                }
            }
        }
        if ready_len == 0 {
            return Ok(());
        }
        // The ticks the marks schedule go to the chunks' containers, which a
        // chunk that arrived since the last tick doesn't have yet
        // (`LevelChunk.registerTickContainerInLevel` comes before
        // `postProcessGeneration`).
        self.sync_tick_chunks();
        let mut batch_marks: Vec<[i32; 3]> = Vec::new();
        for &key in &ready[..ready_len] {
            let Some(chunk) = self.world.chunks.get_mut(&key) else {
                continue;
            };
            let marks = std::mem::take(&mut Arc::make_mut(chunk).postprocess);
            if batch_marks.is_empty() {
                batch_marks = marks;
            } else {
                batch_marks.extend(marks);
            }
        }
        if !batch_marks.is_empty() {
            self.with_level(|b, level, ticks| {
                for [x, y, z] in batch_marks {
                    let pos = BlockPos::new(x, y, z);
                    let state = level.world.block(x, y, z);
                    let facts = level.facts.get(state);
                    let (fluid, liquid_block) = (
                        facts.fluid != Fluid::None,
                        matches!(&*facts.name, "minecraft:water" | "minecraft:lava"),
                    );
                    if fluid {
                        b.scheduled_fluid_tick(level, ticks, pos);
                    }
                    if liquid_block {
                        // LiquidBlock.tick: bubble columns over soul sand and magma.
                        b.scheduled_block_tick(level, ticks, pos);
                    } else {
                        let updated = b.update_from_neighbour_shapes(level, ticks, pos, state);
                        if updated != state {
                            b.set_block(level, ticks, pos, updated, POSTPROCESS_FLAGS);
                        }
                    }
                }
            });
        }
        self.process_level_events()
    }
}
