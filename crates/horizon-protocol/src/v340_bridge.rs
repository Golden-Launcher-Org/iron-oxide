//! The 1.12.2 ↔ 26.3 packet bridge: translates protocol-340 packets into the
//! 26.3 packets the game's multiplayer path already consumes, and 26.3
//! serverbound packets back into protocol-340 bodies.
//!
//! Inbound, the flattening map ([`crate::v340_world`]) turns 1.12.2
//! `id<<4 | meta` sections into 26.3 global block states; light nibble arrays
//! pass through (the layout is the same). 1.12.2 sends light only for
//! sections present in the primary mask; a section the server does not send
//! is empty, so its sky light is 0xFF and its block light 0.
//!
//! Outbound, only the packets that exist in 1.12.2 map through (keep-alive,
//! chat, movement); everything else the modern client sends (teleport
//! acknowledges — the bridge confirms inline, tick ends, batch feedback,
//! client information — sent in the login) is dropped here.

use crate::{
    buf::{self, Codec, Reader, Writer},
    chunk,
    packets::{
        configuration as cfg,
        configuration::{RegistryData, RegistryEntry},
        play::{self, ClockState, SpawnInfo},
    },
    registry::Dynamic,
    v340::{self, clientbound},
    v340_world::backport,
};
use horizon_world::nbt::{Compound, JavaString, Tag};
use serde_json::Value as Json;
use std::{collections::BTreeMap, sync::Arc};

/// `ClientboundLoginPacket` from a 1.12.2 Join Game. The 1.12.2 world is
/// 0..255 tall, so the synthetic dimension types carry `min_y: 0`.
pub fn login_26(jg: &v340::JoinGame) -> play::Login {
    let hardcore = jg.gamemode & 8 != 0;
    play::Login {
        player_id: jg.entity_id,
        hardcore,
        levels: vec![
            "minecraft:overworld".into(),
            "minecraft:the_nether".into(),
            "minecraft:the_end".into(),
        ],
        max_players: jg.max_players as i32,
        chunk_radius: jg.view_distance.max(2),
        simulation_distance: jg.view_distance.max(2),
        reduced_debug_info: jg.reduced_debug,
        show_death_screen: true,
        limited_crafting: false,
        spawn: SpawnInfo {
            dimension_type: dimension_type_id(jg.dimension),
            dimension: dimension_name(jg.dimension).into(),
            seed: 0,
            game_type: (jg.gamemode & 7) as i32,
            previous_game_type: None,
            debug: jg.level_type == "debug_all_block_states",
            flat: jg.level_type == "flat",
            last_death: None,
            portal_cooldown: 0,
            sea_level: 63,
        },
        online_mode: false,
        enforces_secure_chat: false,
    }
}

/// The synthetic registries the game reads after `Event::Joined`: one biome
/// (chunk biome cells all index it), the three 1.12.2 dimension types with
/// their 256-block-tall shapes, and the world clock the day time follows.
pub fn joined_dynamic(jg: &v340::JoinGame) -> Arc<Dynamic> {
    let mut d = Dynamic::default();
    d.add(RegistryData {
        registry: "minecraft:worldgen/biome".into(),
        entries: vec![RegistryEntry {
            id: "minecraft:plains".into(),
            data: None,
        }],
    });
    let mut overworld = BTreeMap::new();
    overworld.insert("min_y".into(), Tag::Int(0));
    overworld.insert("height".into(), Tag::Int(256));
    overworld.insert("logical_height".into(), Tag::Int(256));
    overworld.insert("has_skylight".into(), Tag::Byte(1));
    let mut nether = BTreeMap::new();
    nether.insert("min_y".into(), Tag::Int(0));
    nether.insert("height".into(), Tag::Int(128));
    nether.insert("logical_height".into(), Tag::Int(128));
    nether.insert("has_skylight".into(), Tag::Byte(0));
    let mut end = BTreeMap::new();
    end.insert("min_y".into(), Tag::Int(0));
    end.insert("height".into(), Tag::Int(256));
    end.insert("logical_height".into(), Tag::Int(256));
    end.insert("has_skylight".into(), Tag::Byte(0));
    let dims = [
        ("minecraft:overworld", overworld),
        ("minecraft:the_nether", nether),
        ("minecraft:the_end", end),
    ];
    d.add(RegistryData {
        registry: "minecraft:dimension_type".into(),
        entries: dims
            .into_iter()
            .map(|(id, data)| RegistryEntry {
                id: id.into(),
                data: Some(Tag::Compound(data)),
            })
            .collect(),
    });
    d.add(RegistryData {
        registry: "minecraft:world_clock".into(),
        entries: vec![RegistryEntry {
            id: "minecraft:overworld".into(),
            data: None,
        }],
    });
    let _ = jg;
    Arc::new(d)
}

fn dimension_name(dimension: i8) -> &'static str {
    match dimension {
        -1 => "minecraft:the_nether",
        1 => "minecraft:the_end",
        _ => "minecraft:overworld",
    }
}

fn dimension_type_id(dimension: i8) -> i32 {
    match dimension {
        -1 => 1,
        1 => 2,
        _ => 0,
    }
}

/// 1.12.2 play packets → 26.3 packets. `None`: nothing to forward (dropped,
/// or answered inline by the network thread).
pub fn clientbound_26(id: i32, payload: &[u8]) -> Option<play::Clientbound> {
    let mut r = Reader::new(payload);
    Some(match id {
        clientbound::KEEP_ALIVE => play::Clientbound::KeepAlive(cfg::KeepAlive {
            id: v340::KeepAlive::read(&mut r).ok()?.id,
        }),
        clientbound::JOIN_GAME => {
            play::Clientbound::Login(login_26(&v340::JoinGame::read(&mut r).ok()?))
        }
        clientbound::CHUNK_DATA => {
            play::Clientbound::LevelChunkWithLight(chunk_26(&v340::ChunkData::read(&mut r).ok()?))
        }
        clientbound::POSITION_LOOK => {
            let pl = v340::PositionLook::read(&mut r).ok()?;
            play::Clientbound::PlayerPosition(play::PlayerPosition {
                teleport: pl.teleport_id,
                position: [pl.x, pl.y, pl.z],
                delta: [0.0; 3],
                yaw: pl.yaw,
                pitch: pl.pitch,
                // 1.12.2 teleports to a real server are absolute; relative
                // flags arrive only from plugins and are a later milestone.
                relatives: 0,
            })
        }
        clientbound::CHAT => {
            let c = v340::Chat::read(&mut r).ok()?;
            play::Clientbound::SystemChat(play::SystemChat {
                content: json_to_tag(&serde_json::from_str(&c.json).ok()?),
                overlay: false,
            })
        }
        clientbound::TIME_UPDATE => {
            let t = v340::TimeUpdate::read(&mut r).ok()?;
            play::Clientbound::SetTime(play::SetTime {
                game_time: t.world_age,
                clocks: vec![ClockState {
                    clock: 0,
                    total_ticks: t.time_of_day,
                    partial_tick: 0.0,
                    rate: 1.0,
                }],
            })
        }
        clientbound::DISCONNECT => {
            let d = v340::Disconnect::read(&mut r).ok()?;
            play::Clientbound::Disconnect(cfg::Disconnect {
                reason: json_to_tag(&serde_json::from_str(&d.reason).ok()?),
            })
        }
        clientbound::BLOCK_CHANGE => {
            let b = v340::BlockChange::read(&mut r).ok()?;
            let state = (b.block >> 4) as u16;
            let meta = (b.block & 0xF) as u16;
            play::Clientbound::BlockUpdate(play::BlockUpdate {
                pos: pos_from_long(b.position),
                state: backport().block_state(state, meta) as i32,
            })
        }
        _ => return None,
    })
}

/// A 1.12.2 Chunk Data packet → a 26.3 chunk column with light. Sections the
/// server does not send are empty: full sky light, no block light.
fn chunk_26(chunk: &v340::ChunkData) -> play::LevelChunkWithLight {
    let bp = backport();
    let skylight = true; // 1.12.2 omits sky light only in the Nether (a later milestone)
    let mut sections = Vec::new();
    let mut sky_layers = Vec::new();
    let mut sky_mask = Vec::new();
    let mut block_layers = Vec::new();
    let mut block_mask = Vec::new();
    for section in 0..16u32 {
        // Light slot 0 is the section below the world (min_y 0 → −1).
        let slot = section as usize + 1;
        match chunk.section_blocks(section, skylight) {
            Some(shorts) => {
                let states: Vec<i32> = bp
                    .section_states(&shorts)
                    .iter()
                    .map(|&s| s as i32)
                    .collect();
                let non_empty = states.iter().filter(|&&s| s != 0).count() as i16;
                sections.push(crate::chunk::Section {
                    non_empty,
                    fluids: 0,
                    states: crate::chunk::Paletted::from_values(
                        &states,
                        crate::chunk::Strategy::Blocks,
                        16,
                    ),
                    biomes: crate::chunk::Paletted::from_values(
                        &[0; 64],
                        crate::chunk::Strategy::Biomes,
                        0,
                    ),
                });
                let offset = section as usize * chunk.section_len(skylight);
                let light_at = |from: usize| {
                    chunk
                        .data
                        .get(offset + from..offset + from + 2048)
                        .map(<[u8]>::to_vec)
                        .unwrap_or_else(|| vec![0; 2048])
                };
                block_layers.push(light_at(8192));
                buf::set_bit(&mut block_mask, slot);
                sky_layers.push(light_at(8192 + 2048));
                buf::set_bit(&mut sky_mask, slot);
            }
            None => {
                // An unsent section is air: sky light 15, no block light.
                sky_layers.push(vec![0xFF; 2048]);
                buf::set_bit(&mut sky_mask, slot);
            }
        }
    }
    play::LevelChunkWithLight {
        x: chunk.chunk_x,
        z: chunk.chunk_z,
        chunk: chunk::ChunkData {
            heightmaps: vec![(4, vec![0; 37])],
            buffer: crate::chunk::ChunkData::from_sections(&sections),
            block_entities: Vec::new(),
        },
        light: crate::chunk::LightData {
            sky_mask,
            block_mask,
            empty_sky_mask: Vec::new(),
            empty_block_mask: Vec::new(),
            sky: sky_layers,
            block: block_layers,
        },
    }
}

/// 26.3 serverbound packets → 1.12.2 wire bodies (VarInt id + payload).
/// `None`: no 1.12.2 equivalent; the network thread drops the packet.
pub fn serverbound_340(packet: &play::Serverbound) -> Option<Vec<u8>> {
    use v340::serverbound as out;
    let mut w = Writer::new();
    match packet {
        play::Serverbound::KeepAlive(k) => {
            w.varint(out::KEEP_ALIVE);
            v340::KeepAliveOut::write(&v340::KeepAliveOut { id: k.id }, &mut w);
        }
        play::Serverbound::Chat(c) => {
            w.varint(out::CHAT);
            v340::ChatOut::write(
                &v340::ChatOut {
                    message: c.message.clone(),
                },
                &mut w,
            );
        }
        play::Serverbound::MovePlayerPos(p) => {
            w.varint(out::PLAYER_POSITION);
            v340::PlayerPosition::write(
                &v340::PlayerPosition {
                    x: p.x,
                    y: p.y,
                    z: p.z,
                    on_ground: p.flags & 1 != 0,
                },
                &mut w,
            );
        }
        play::Serverbound::MovePlayerPosRot(p) => {
            w.varint(out::PLAYER_POSITION_LOOK);
            v340::PlayerPosLookOut::write(
                &v340::PlayerPosLookOut {
                    x: p.x,
                    y: p.y,
                    z: p.z,
                    yaw: p.yaw,
                    pitch: p.pitch,
                    on_ground: p.flags & 1 != 0,
                },
                &mut w,
            );
        }
        play::Serverbound::MovePlayerRot(p) => {
            w.varint(out::PLAYER_LOOK);
            v340::PlayerLookOut::write(
                &v340::PlayerLookOut {
                    yaw: p.yaw,
                    pitch: p.pitch,
                    on_ground: p.flags & 1 != 0,
                },
                &mut w,
            );
        }
        play::Serverbound::PlayerAction(a) => {
            // The dig actions map 1:1 onto 1.12.2's statuses; the destroy
            // sequence number is a modern concept and is dropped. Placement
            // (UseItemOn) needs the held stack and lands with inventory.
            let status = match a.action {
                0..=6 => a.action as i8,
                _ => return None,
            };
            w.varint(out::PLAYER_DIGGING);
            v340::PlayerDigging::write(
                &v340::PlayerDigging {
                    status,
                    position: pos_long(&a.pos),
                    face: a.direction as i8,
                },
                &mut w,
            );
        }
        _ => return None,
    }
    Some(w.data)
}

/// A block position as 1.12.2 packs one: x (26 bits) | z (26) | y (12).
pub fn pos_long(pos: &[i32; 3]) -> i64 {
    ((pos[0] as i64 & 0x3FF_FFFF) << 38)
        | ((pos[2] as i64 & 0x3FF_FFFF) << 12)
        | (pos[1] as i64 & 0xFFF)
}

/// The inverse of [`pos_long`].
pub fn pos_from_long(packed: i64) -> [i32; 3] {
    [
        (packed >> 38) as i32,
        ((packed << 52) >> 52) as i32,
        ((packed << 26) >> 38) as i32,
    ]
}

/// A 1.12.2 text component JSON → the 26.3 component NBT. The formats are
/// structurally the same (`text`, `color`, `bold`, `extra`, ...); numbers and
/// booleans take their NBT forms.
pub fn json_to_tag(json: &Json) -> Tag {
    match json {
        Json::String(s) => Tag::String(JavaString::from(s.as_str())),
        Json::Bool(b) => Tag::Byte(*b as i8),
        Json::Number(n) => {
            if let Some(i) = n.as_i64() {
                Tag::Int(i as i32)
            } else {
                Tag::Float((n.as_f64().unwrap_or(0.0) as f32).to_bits())
            }
        }
        Json::Array(items) => Tag::List(items.iter().map(json_to_tag).collect::<Vec<_>>().into()),
        Json::Object(map) => {
            let mut out = Compound::new();
            for (key, value) in map {
                out.insert(JavaString::from(key.as_str()), json_to_tag(value));
            }
            Tag::Compound(out)
        }
        Json::Null => Tag::End,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buf::Reader;

    /// A 1.12.2 chunk with one present section holding 8 stone variants
    /// (`id<<4 | meta`), ground-up: block light, sky light and biomes.
    fn v340_chunk() -> v340::ChunkData {
        let mut w = Vec::new();
        w.extend_from_slice(&7i32.to_be_bytes());
        w.extend_from_slice(&(-3i32).to_be_bytes());
        w.push(1); // ground up
        crate::buf::write_varint(&mut w, 1); // primary mask: section 0
        crate::buf::write_varint(&mut w, 8192 + 2048 + 2048 + 256);
        for meta in 0..8u16 {
            w.extend_from_slice(&((1 << 4) | meta).to_be_bytes());
        }
        w.extend_from_slice(&vec![0u8; 8192 - 16]);
        w.extend_from_slice(&[7u8; 2048]); // block light
        w.extend_from_slice(&[9u8; 2048]); // sky light
        w.extend_from_slice(&[1u8; 256]); // biomes: plains
        crate::buf::write_varint(&mut w, 0); // no block entities
        v340::ChunkData::read(&mut Reader::new(&w)).unwrap()
    }

    #[test]
    fn chunk_translation_flattens_and_lights() {
        let p = chunk_26(&v340_chunk());
        assert_eq!((p.x, p.z), (7, -3));
        // The buffer's section 0 decodes with the flattening table: the first
        // 8 slots are stone's 26.3 states, and the palette holds each variant.
        let s0 = chunk::Section::read(&mut Reader::new(&p.chunk.buffer), 4, 0).unwrap();
        assert_eq!(s0.non_empty, 8);
        assert_eq!(s0.states.get(0), 1, "stone meta 0 is 26.3 state 1");
        assert_eq!(
            s0.states.get(1),
            backport().block_state(1, 1) as i32,
            "granite"
        );
        // Light: 16 sky slots (below-world + the 16 sections), the present
        // one carries the packet's 0x99… sky bytes, the absent ones 0xFF.
        assert_eq!(crate::buf::bit(&p.light.sky_mask, 1), true);
        assert_eq!(crate::buf::bit(&p.light.sky_mask, 16), true);
        assert_eq!(p.light.sky.len(), 16);
        assert!(p.light.sky[0].iter().all(|&b| b == 9), "sent sky light");
        assert!(p.light.sky[1].iter().all(|&b| b == 0xFF), "air section sky");
        assert_eq!(p.light.block.len(), 1);
        assert!(p.light.block[0].iter().all(|&b| b == 7), "sent block light");
    }

    #[test]
    fn join_game_becomes_a_26_3_login() {
        let jg = v340::JoinGame {
            entity_id: 42,
            gamemode: 1,
            dimension: -1,
            difficulty: 2,
            max_players: 20,
            level_type: "flat".into(),
            view_distance: 10,
            reduced_debug: false,
        };
        let login = login_26(&jg);
        assert_eq!(login.player_id, 42);
        assert_eq!(login.spawn.dimension, "minecraft:the_nether");
        assert_eq!(login.spawn.dimension_type, 1);
        assert_eq!(login.spawn.game_type, 1);
        assert!(login.spawn.flat);
        assert_eq!(login.levels.len(), 3);
        // The synthetic registries: one biome, three 0..255 dimensions.
        let d = joined_dynamic(&jg);
        let overworld = d.dimension(0);
        assert_eq!((overworld.min_y, overworld.height), (0, 256));
        assert!(overworld.has_skylight);
        let nether = d.dimension(1);
        assert_eq!(
            (nether.min_y, nether.height, nether.logical_height),
            (0, 128, 128)
        );
        assert!(!nether.has_skylight);
    }

    #[test]
    fn position_look_keeps_the_teleport_id() {
        let mut w = Writer::new();
        v340::PositionLook::write(
            &v340::PositionLook {
                x: 875.5,
                y: 4.0,
                z: 1235.5,
                yaw: 180.0,
                pitch: -10.0,
                flags: 0,
                teleport_id: 7,
            },
            &mut w,
        );
        let Some(play::Clientbound::PlayerPosition(p)) =
            clientbound_26(clientbound::POSITION_LOOK, &w.data)
        else {
            panic!("position look must translate");
        };
        assert_eq!(p.teleport, 7);
        assert_eq!(p.position, [875.5, 4.0, 1235.5]);
        assert_eq!(p.relatives, 0);
    }

    #[test]
    fn client_movement_becomes_1_12_2_bodies() {
        let id = |body: &Vec<u8>| {
            let mut r = Reader::new(body);
            r.varint().unwrap()
        };
        let keep = play::Serverbound::KeepAlive(cfg::KeepAlive { id: 12345 });
        let body = serverbound_340(&keep).unwrap();
        assert_eq!(id(&body), v340::serverbound::KEEP_ALIVE);

        let pos = play::Serverbound::MovePlayerPosRot(play::MovePlayerPosRot {
            x: 1.0,
            y: 64.0,
            z: 2.0,
            yaw: 90.0,
            pitch: 0.0,
            flags: 1,
        });
        let pos_body = serverbound_340(&pos).unwrap();
        let mut r = Reader::new(&pos_body);
        assert_eq!(r.varint().unwrap(), v340::serverbound::PLAYER_POSITION_LOOK);
        let back = v340::PlayerPosLookOut::read(&mut r).unwrap();
        assert_eq!(
            (back.x, back.y, back.z, back.on_ground),
            (1.0, 64.0, 2.0, true)
        );

        // Packets 1.12.2 has no equivalent for are dropped.
        assert!(
            serverbound_340(&play::Serverbound::AcceptTeleportation(
                play::AcceptTeleportation {
                    id: 1,
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    yaw: 0.0,
                    pitch: 0.0,
                }
            ))
            .is_none()
        );
        assert!(
            serverbound_340(&play::Serverbound::ClientTickEnd(crate::packets::Empty)).is_none()
        );
    }

    #[test]
    fn block_change_flattens_through_the_table() {
        // 1.12.2 wool at (16, 70, -17): packed position, id<<4 | meta.
        let mut w = Writer::new();
        v340::BlockChange::write(
            &v340::BlockChange {
                position: pos_long(&[16, 70, -17]),
                block: (35 << 4) | 14, // red wool
            },
            &mut w,
        );
        let Some(play::Clientbound::BlockUpdate(p)) =
            clientbound_26(clientbound::BLOCK_CHANGE, &w.data)
        else {
            panic!("block change must translate");
        };
        assert_eq!(p.pos, [16, 70, -17]);
        assert_eq!(p.state, backport().block_state(35, 14) as i32);
    }

    #[test]
    fn digging_actions_pack_1_12_2_bodies() {
        let action = play::Serverbound::PlayerAction(play::PlayerAction {
            action: 0, // start destroying
            pos: [16, 70, -17],
            direction: 1, // up
            sequence: 42, // dropped: a modern concept
        });
        let body = serverbound_340(&action).unwrap();
        let mut r = Reader::new(&body);
        assert_eq!(r.varint().unwrap(), v340::serverbound::PLAYER_DIGGING);
        let back = v340::PlayerDigging::read(&mut r).unwrap();
        assert_eq!(back.status, 0);
        assert_eq!(back.face, 1);
        assert_eq!(pos_from_long(back.position), [16, 70, -17]);
    }

    #[test]
    fn position_packing_round_trips() {
        for pos in [[0, 0, 0], [16, 70, -17], [-1_048_576, 2_031, 1_048_575]] {
            assert_eq!(pos_from_long(pos_long(&pos)), pos);
        }
    }

    #[test]
    fn chat_json_becomes_a_component_tag() {
        let json: Json = serde_json::from_str(
            r#"{"text":"hi ","color":"red","extra":[{"text":"you","bold":true}]}"#,
        )
        .unwrap();
        let tag = json_to_tag(&json);
        let Tag::Compound(c) = &tag else {
            panic!("component is a compound");
        };
        assert_eq!(
            c.get(&JavaString::from("text")),
            Some(&Tag::String("hi ".into()))
        );
        assert_eq!(
            c.get(&JavaString::from("color")),
            Some(&Tag::String("red".into()))
        );
        assert!(matches!(
            c.get(&JavaString::from("extra")),
            Some(Tag::List(_))
        ));
    }
}
