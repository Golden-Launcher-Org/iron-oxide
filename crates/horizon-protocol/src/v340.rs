//! Minecraft **1.12.2** (protocol 340) — the first backport target beside
//! the shipped 26.3 generation.
//!
//! Same engine, older wire: offline-mode login, the play-state packets the
//! client needs to join a real 1.12.2 server (ids verified against the
//! archived wiki.vg protocol 340 page and differentially against the
//! official server jar), compression through the shared [`crate::frame`]
//! layer.
//!
//! Not implemented yet: encryption (online mode), entity metadata, the full
//! 1.12 chunk section decode (the header parser is here).

use crate::{
    Result,
    buf::Codec,
    buf::{Bool, Byte, Double, Float, Int, Long, Reader, StrN, UByte, VarInt, Writer},
    frame, packet,
};
use std::io::{Read, Write};
use std::net::TcpStream;

/// Protocol version of Minecraft 1.12.2.
pub const PROTOCOL_VERSION: i32 = 340;

/// Serverbound packet ids (Play, protocol 340).
pub mod serverbound {
    pub const TELEPORT_CONFIRM: i32 = 0x00;
    pub const CHAT: i32 = 0x02;
    pub const CLIENT_SETTINGS: i32 = 0x04;
    pub const KEEP_ALIVE: i32 = 0x0B;
    pub const PLAYER_POSITION: i32 = 0x0D;
    pub const PLAYER_POSITION_LOOK: i32 = 0x0E;
    pub const PLAYER_LOOK: i32 = 0x0F;
    pub const PLAYER_DIGGING: i32 = 0x13;
}

/// Clientbound packet ids (Play, protocol 340).
pub mod clientbound {
    pub const CHAT: i32 = 0x0F;
    pub const DISCONNECT: i32 = 0x1A;
    pub const KEEP_ALIVE: i32 = 0x1F;
    pub const CHUNK_DATA: i32 = 0x20;
    pub const JOIN_GAME: i32 = 0x23;
    pub const POSITION_LOOK: i32 = 0x2F;
    pub const BLOCK_CHANGE: i32 = 0x0B;
    pub const TIME_UPDATE: i32 = 0x47;
}

packet!(
    /// Serverbound Login Start: the offline-mode username (max 16 chars).
    LoginStart {
        name: String => StrN<16>,
    }
);

packet!(
    /// Clientbound Login Success — 1.12.2 sends the UUID as a dashed string.
    LoginSuccess {
        uuid: String => StrN<36>,
        username: String => StrN<16>,
    }
);

packet!(
    /// Clientbound Set Compression; negative disables compression.
    SetCompression {
        threshold: i32 => VarInt,
    }
);

packet!(
    /// Clientbound Join Game.
    JoinGame {
        entity_id: i32 => Int,
        gamemode: i8 => Byte,
        dimension: i8 => Byte,
        difficulty: i8 => Byte,
        max_players: i8 => Byte,
        level_type: String => StrN<16>,
        view_distance: i32 => VarInt,
        reduced_debug: bool => Bool,
    }
);

packet!(
    /// Clientbound Keep Alive; the client echoes the same id.
    KeepAlive {
        id: i64 => Long,
    }
);

packet!(
    /// Serverbound Keep Alive echo.
    KeepAliveOut {
        id: i64 => Long,
    }
);

packet!(
    /// Clientbound Chat Message.
    Chat {
        json: String => StrN<262144>,
        position: i8 => Byte,
    }
);

packet!(
    /// Serverbound Chat Message (256 chars max).
    ChatOut {
        message: String => StrN<256>,
    }
);

packet!(
    /// Clientbound Disconnect (play).
    Disconnect {
        reason: String => StrN<262144>,
    }
);

packet!(
    /// Clientbound Time Update.
    TimeUpdate {
        world_age: i64 => Long,
        time_of_day: i64 => Long,
    }
);

packet!(
    /// Serverbound Teleport Confirm (1.12.2's echo of 0x2F's teleport id).
    TeleportConfirm {
        teleport_id: i32 => VarInt,
    }
);

packet!(
    /// Clientbound Block Change: a packed position and `id<<4 | meta`.
    BlockChange {
        position: i64 => Long,
        block: i32 => VarInt,
    }
);

packet!(
    /// Serverbound Player Digging (start/cancel/finish, drop, release, swap).
    PlayerDigging {
        status: i8 => Byte,
        position: i64 => Long,
        face: i8 => Byte,
    }
);

packet!(
    /// Clientbound Player Position And Look; 1.12.2 adds the teleport id.
    PositionLook {
        x: f64 => Double,
        y: f64 => Double,
        z: f64 => Double,
        yaw: f32 => Float,
        pitch: f32 => Float,
        flags: u8 => UByte,
        teleport_id: i32 => VarInt,
    }
);

packet!(
    /// Serverbound Player Position (feet + on-ground).
    PlayerPosition {
        x: f64 => Double,
        y: f64 => Double,
        z: f64 => Double,
        on_ground: bool => Bool,
    }
);

packet!(
    /// Serverbound Player Position And Look (feet, rotation + on-ground).
    PlayerPosLookOut {
        x: f64 => Double,
        y: f64 => Double,
        z: f64 => Double,
        yaw: f32 => Float,
        pitch: f32 => Float,
        on_ground: bool => Bool,
    }
);

packet!(
    /// Serverbound Player Look (rotation + on-ground only).
    PlayerLookOut {
        yaw: f32 => Float,
        pitch: f32 => Float,
        on_ground: bool => Bool,
    }
);

packet!(
    /// Serverbound Client Settings.
    ClientSettings {
        locale: String => StrN<16>,
        view_distance: i8 => Byte,
        chat_mode: i32 => VarInt,
        chat_colors: bool => Bool,
        displayed_skin_parts: u8 => UByte,
        main_hand: i32 => VarInt,
    }
);

/// The Chunk Data header plus the raw section blob. Sections in 1.12.2 are
/// 4096 big-endian shorts (id<<4 | meta), 2048 bytes block light and, in the
/// overworld, 2048 bytes sky light; ground-up chunks append 256 biome bytes.
#[derive(Debug, Clone)]
pub struct ChunkData {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub ground_up: bool,
    pub primary_mask: u16,
    pub data: Vec<u8>,
    pub block_entities: i32,
}

impl ChunkData {
    pub fn read(r: &mut Reader) -> Result<Self> {
        Ok(ChunkData {
            chunk_x: r.i32()?,
            chunk_z: r.i32()?,
            ground_up: r.bool()?,
            primary_mask: r.varint()? as u16,
            data: {
                let len = r.varint()? as usize;
                r.bytes(len)?.to_vec()
            },
            block_entities: r.varint()?,
        })
    }

    /// Section byte size (sky light iff overworld).
    pub fn section_len(&self, skylight: bool) -> usize {
        8192 + 2048 + if skylight { 2048 } else { 0 }
    }

    /// The section's block ids as `id<<4 | meta` shorts — the same packing
    /// the 1.12.2 network uses, ready for the world layer's backport codec.
    pub fn section_blocks(&self, section: u32, skylight: bool) -> Option<Vec<u16>> {
        if self.primary_mask & (1 << section) == 0 {
            return None;
        }
        let offset = section as usize * self.section_len(skylight);
        if self.data.len() < offset + 8192 {
            return None;
        }
        Some(
            self.data[offset..offset + 8192]
                .chunks_exact(2)
                .map(|p| u16::from_be_bytes([p[0], p[1]]))
                .collect(),
        )
    }
}

/// Events the connection surfaces to the application.
#[derive(Debug, Clone)]
pub enum Event {
    Status(String),
    LoggedIn {
        uuid: String,
        username: String,
    },
    Joined(JoinGame),
    Chat {
        json: String,
        position: i8,
    },
    ChunksLoaded {
        count: u32,
    },
    Teleported(PositionLook),
    TimeUpdate(TimeUpdate),
    Disconnected {
        reason: String,
    },
    /// A packet this backport does not model yet.
    Unmodeled {
        id: i32,
        len: usize,
    },
}

/// What the application sends from the play state.
#[derive(Debug, Clone)]
pub enum Outgoing {
    Chat(String),
    Position {
        x: f64,
        y: f64,
        z: f64,
        on_ground: bool,
    },
}

enum Transport {
    Plain,
    Zlib { threshold: usize },
}

/// Maps protocol errors onto the connection's io-based surface.
fn io(e: crate::Error) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, e)
}

/// A synchronous 1.12.2 client connection (offline mode).
pub struct Connection {
    stream: TcpStream,
    read_buf: Vec<u8>,
    transport: Transport,
    login_success: Option<LoginSuccess>,
}

/// The Handshake packet body (id + protocol 340 + address + port + intent),
/// as the shared framing layer expects it.
pub fn intention_body(addr: &str, intent: i32) -> Vec<u8> {
    let mut w = Writer::new();
    w.varint(0x00); // Handshake packet id
    w.varint(PROTOCOL_VERSION);
    w.string(addr.split(':').next().unwrap_or(addr));
    w.u16(
        addr.rsplit(':')
            .next()
            .and_then(|p| p.parse().ok())
            .unwrap_or(25565),
    );
    w.varint(intent);
    w.data
}

impl Connection {
    pub fn connect(addr: &str) -> std::io::Result<Self> {
        Ok(Connection {
            stream: TcpStream::connect(addr)?,
            read_buf: Vec::new(),
            transport: Transport::Plain,
            login_success: None,
        })
    }

    fn send_body(&mut self, id: i32, body: &[u8]) -> std::io::Result<()> {
        let mut w = Writer::new();
        w.varint(id);
        w.data.extend_from_slice(body);
        let framed = match &self.transport {
            Transport::Plain => frame::encode(&w.data, None),
            Transport::Zlib { threshold } => frame::encode(&w.data, Some(*threshold)),
        }
        .map_err(io)?;
        self.stream.write_all(&framed)
    }

    fn read_body(&mut self) -> std::io::Result<(i32, Vec<u8>)> {
        loop {
            if let Some(payload) = frame::split(&mut self.read_buf).map_err(io)? {
                let (id, body): (i32, Vec<u8>) = match &self.transport {
                    Transport::Plain => {
                        let mut r = Reader::new(&payload);
                        let id = r.varint().map_err(io)?;
                        (id, r.rest().to_vec())
                    }
                    Transport::Zlib { threshold } => {
                        // decompress_slice reads the Data Length varint itself,
                        // validates it against the connection threshold and
                        // returns the decoded id + body.
                        let decoded =
                            frame::decompress_slice(&payload, Some(*threshold)).map_err(io)?;
                        let mut r = Reader::new(&decoded);
                        let id = r.varint().map_err(io)?;
                        (id, r.rest().to_vec())
                    }
                };
                return Ok((id, body));
            }
            let mut chunk = [0u8; 8192];
            let n = self.stream.read(&mut chunk)?;
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "server closed",
                ));
            }
            self.read_buf.extend_from_slice(&chunk[..n]);
        }
    }

    fn send_packet(&mut self, id: i32, write: impl FnOnce(&mut Writer)) -> std::io::Result<()> {
        let mut w = Writer::new();
        w.varint(id);
        write(&mut w);
        let body = w.data;
        self.send_body(id, &body)
    }

    /// Server list ping (intent 1): returns the status JSON response.
    pub fn status_ping(addr: &str) -> std::io::Result<String> {
        let mut conn = Connection::connect(addr)?;
        conn.send_body(0x00, &intention_body(addr, 1))?;
        conn.send_packet(0x00, |_| {})?; // Request (empty)
        let (id, payload) = conn.read_body()?;
        if id != 0x00 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("expected status response, got {id}"),
            ));
        }
        let json = Reader::new(&payload).string(32767).map_err(io)?;
        let mut w = Writer::new();
        w.varint(0x01);
        w.i64(0);
        conn.send_body(0x01, &w.data)?;
        let _ = conn.read_body()?;
        Ok(json)
    }

    /// Offline-mode login. Servers demanding encryption reject with
    /// PermissionDenied (online mode is a later backport milestone).
    pub fn login(addr: &str, username: &str) -> std::io::Result<Self> {
        let mut conn = Connection::connect(addr)?;
        conn.send_body(0x00, &intention_body(addr, 2))?;
        conn.send_packet(0x00, |w| {
            let start = LoginStart {
                name: username.to_string(),
            };
            LoginStart::write(&start, w);
        })?;
        loop {
            let (id, payload) = conn.read_body()?;
            match id {
                0x03 => {
                    let sc = SetCompression::read(&mut Reader::new(&payload)).map_err(io)?;
                    conn.transport = if sc.threshold >= 0 {
                        Transport::Zlib {
                            threshold: sc.threshold as usize,
                        }
                    } else {
                        Transport::Plain
                    };
                }
                0x02 => {
                    conn.login_success =
                        Some(LoginSuccess::read(&mut Reader::new(&payload)).map_err(io)?);
                    return Ok(conn);
                }
                0x00 => {
                    let d = Disconnect::read(&mut Reader::new(&payload)).map_err(io)?;
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::ConnectionRefused,
                        format!("login rejected: {}", d.reason),
                    ));
                }
                0x01 => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "server demands online-mode encryption (not supported yet)",
                    ));
                }
                _ => {}
            }
        }
    }

    /// The play loop: answers keep-alives, confirms teleports, counts
    /// chunks, surfaces events. Blocking until `stop` returns true.
    pub fn play(
        &mut self,
        stop: &dyn Fn() -> bool,
        mut on_event: impl FnMut(Event),
    ) -> std::io::Result<()> {
        if let Some(ok) = self.login_success.take() {
            on_event(Event::LoggedIn {
                uuid: ok.uuid,
                username: ok.username,
            });
        }
        let mut settings_sent = false;
        let mut chunks: u32 = 0;
        loop {
            if stop() {
                return Ok(());
            }
            let (id, payload) = self.read_body()?;
            match id {
                clientbound::KEEP_ALIVE => {
                    let ka = KeepAlive::read(&mut Reader::new(&payload)).map_err(io)?;
                    self.send_packet(serverbound::KEEP_ALIVE, |w| {
                        let echo = KeepAliveOut { id: ka.id };
                        KeepAliveOut::write(&echo, w);
                    })?;
                }
                clientbound::JOIN_GAME => {
                    let jg = JoinGame::read(&mut Reader::new(&payload)).map_err(io)?;
                    // Vanilla sends Client Settings after Join Game arrives —
                    // sending it earlier races the server's state switch.
                    if !settings_sent {
                        let settings = ClientSettings {
                            locale: "en_US".into(),
                            view_distance: 8,
                            chat_mode: 0,
                            chat_colors: true,
                            displayed_skin_parts: 127,
                            main_hand: 1,
                        };
                        self.send_packet(serverbound::CLIENT_SETTINGS, |w| {
                            ClientSettings::write(&settings, w);
                        })?;
                        settings_sent = true;
                    }
                    on_event(Event::Joined(jg));
                }
                clientbound::CHAT => {
                    let c = Chat::read(&mut Reader::new(&payload)).map_err(io)?;
                    on_event(Event::Chat {
                        json: c.json,
                        position: c.position,
                    });
                }
                clientbound::CHUNK_DATA => {
                    let _header = ChunkData::read(&mut Reader::new(&payload)).map_err(io)?;
                    chunks += 1;
                    on_event(Event::ChunksLoaded { count: chunks });
                }
                clientbound::POSITION_LOOK => {
                    let pl = PositionLook::read(&mut Reader::new(&payload)).map_err(io)?;
                    self.send_packet(serverbound::TELEPORT_CONFIRM, |w| {
                        let confirm = TeleportConfirm {
                            teleport_id: pl.teleport_id,
                        };
                        TeleportConfirm::write(&confirm, w);
                    })?;
                    self.send_packet(serverbound::PLAYER_POSITION, |w| {
                        let position = PlayerPosition {
                            x: pl.x,
                            y: pl.y,
                            z: pl.z,
                            on_ground: true,
                        };
                        PlayerPosition::write(&position, w);
                    })?;
                    on_event(Event::Teleported(pl));
                }
                clientbound::TIME_UPDATE => {
                    let t = TimeUpdate::read(&mut Reader::new(&payload)).map_err(io)?;
                    on_event(Event::TimeUpdate(t));
                }
                clientbound::DISCONNECT => {
                    let d = Disconnect::read(&mut Reader::new(&payload)).map_err(io)?;
                    on_event(Event::Disconnected { reason: d.reason });
                    return Ok(());
                }
                other => on_event(Event::Unmodeled {
                    id: other,
                    len: payload.len(),
                }),
            }
        }
    }

    pub fn send(&mut self, out: Outgoing) -> std::io::Result<()> {
        match out {
            Outgoing::Chat(text) => {
                let chat = ChatOut { message: text };
                self.send_packet(serverbound::CHAT, |w| {
                    ChatOut::write(&chat, w);
                })
            }
            Outgoing::Position { x, y, z, on_ground } => {
                let position = PlayerPosition { x, y, z, on_ground };
                self.send_packet(serverbound::PLAYER_POSITION, |w| {
                    PlayerPosition::write(&position, w);
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intention_frames_protocol_340() {
        let body = intention_body("127.0.0.1:25565", 2);
        // VarInt 0x00 id, VarInt 340 = D4 02, "127.0.0.1" (9), port, intent 2.
        assert_eq!(body[0], 0x00);
        assert_eq!(&body[1..3], &[0xD4, 0x02]);
        assert_eq!(body[3], 9);
        assert_eq!(&body[4..13], b"127.0.0.1");
        assert_eq!(&body[13..15], &[0x63, 0xDD]); // 25565
        assert_eq!(body[15], 2);
    }

    #[test]
    fn login_start_round_trip() {
        let start = LoginStart {
            name: "Steve".into(),
        };
        let mut w = Writer::new();
        LoginStart::write(&start, &mut w);
        assert_eq!(w.data[0], 5);
        assert_eq!(&w.data[1..], b"Steve");
        let back = LoginStart::read(&mut Reader::new(&w.data)).unwrap();
        assert_eq!(back, start);
    }

    #[test]
    fn join_game_shape() {
        let join = JoinGame {
            entity_id: 42,
            gamemode: 1,
            dimension: 0,
            difficulty: 2,
            max_players: 20,
            level_type: "default".into(),
            view_distance: 8,
            reduced_debug: false,
        };
        let mut w = Writer::new();
        JoinGame::write(&join, &mut w);
        assert_eq!(w.data.len(), 4 + 1 + 1 + 1 + 1 + 8 + 1 + 1);
        let back = JoinGame::read(&mut Reader::new(&w.data)).unwrap();
        assert_eq!(back, join);
    }

    #[test]
    fn position_look_carries_teleport_id() {
        let pl = PositionLook {
            x: 875.5,
            y: 4.0,
            z: 1235.5,
            yaw: 0.0,
            pitch: 0.0,
            flags: 0,
            teleport_id: 7,
        };
        let mut w = Writer::new();
        PositionLook::write(&pl, &mut w);
        let back = PositionLook::read(&mut Reader::new(&w.data)).unwrap();
        assert_eq!(back.teleport_id, 7);
    }

    #[test]
    fn chunk_header_sections() {
        let mut w = Writer::new();
        w.i32(7);
        w.i32(-3);
        w.bool(true);
        w.varint(1);
        w.varint(8192 + 2048 + 2048);
        for block in 0..8u16 {
            w.u16((1 << 4) | block); // stone in the first 8 slots
        }
        w.data.extend_from_slice(&[0u8; 8192 - 16]);
        w.data.extend_from_slice(&[0u8; 4096]); // block + sky light
        w.data.extend_from_slice(&[0u8; 256]); // biomes
        w.varint(0);

        let header = ChunkData::read(&mut Reader::new(&w.data)).unwrap();
        assert_eq!((header.chunk_x, header.chunk_z), (7, -3));
        let blocks = header.section_blocks(0, true).expect("section 0 present");
        assert_eq!(blocks[0], 1 << 4);
        assert_eq!(blocks[8], 0);
        assert!(header.section_blocks(1, true).is_none());
    }

    #[test]
    fn compression_round_trip_through_the_frame_layer() {
        let body = {
            let mut w = Writer::new();
            w.varint(0x1F);
            w.i64(12345);
            w.data
        };

        // Below the threshold: Data Length 0, payload stored uncompressed.
        let framed = frame::encode(&body, Some(256)).unwrap();
        let payload = frame::split(&mut framed.clone()).unwrap().unwrap();
        let decoded = frame::decompress_slice(&payload, Some(256)).unwrap();
        assert_eq!(&decoded[..], &body[..]);

        // Above the threshold: zlib-compressed, Data Length = uncompressed size.
        let big: Vec<u8> = (0..600u32).map(|i| (i % 251) as u8).collect();
        let framed = frame::encode(&big, Some(256)).unwrap();
        let payload = frame::split(&mut framed.clone()).unwrap().unwrap();
        let decoded = frame::decompress_slice(&payload, Some(256)).unwrap();
        assert_eq!(&decoded[..], &big[..]);
    }
}
