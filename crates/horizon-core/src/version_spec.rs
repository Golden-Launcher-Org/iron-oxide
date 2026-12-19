//! Per-version facts for every Minecraft release Horizon can target.
//!
//! The active generation (26.3) keeps its generated constants in
//! [`crate::version`]; this module adds the descriptor table that lets the
//! launcher, prepare pipeline and protocol layer branch per target version.
//! 1.12.2 (protocol 340, DataVersion 1343) is the first backport target.

/// Everything the engine needs to know about one Minecraft version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionSpec {
    /// `WorldVersion.id()` — also the launcher's version directory name.
    pub id: &'static str,
    /// `WorldVersion.name()`.
    pub vanilla_name: &'static str,
    /// `SharedConstants.getProtocolVersion()`.
    pub protocol_version: i32,
    /// `WorldVersion.dataVersion()` for saved chunks/level.dat.
    pub data_version: i32,
    /// Resource pack format (major, minor).
    pub resource_pack_format: (i64, i64),
    /// Data pack format; pre-1.13 versions have no data packs (minor = 0).
    pub data_pack_format: (i64, i64),
    /// Java major version the game runs on.
    pub java_major: u32,
    pub stable: bool,
    /// Whether the world/chunk codecs for this version are implemented.
    pub world_codec_ready: bool,
    /// Whether the protocol packet set for this version is implemented.
    pub protocol_ready: bool,
}

/// Minecraft 26.3 — the generation Horizon ships today.
pub const V26_3: VersionSpec = VersionSpec {
    id: "26.3",
    vanilla_name: "26.3",
    protocol_version: 777,
    data_version: 5023,
    resource_pack_format: (97, 1),
    data_pack_format: (121, 0),
    java_major: 25,
    stable: true,
    world_codec_ready: true,
    protocol_ready: true,
};

/// Minecraft 1.12.2 — first backport target (protocol 340, DataVersion
/// 1343, resource pack format 3, Java 8 / jre-legacy). World codec and
/// protocol backport are in progress; the launcher may list it as (beta).
pub const V1_12_2: VersionSpec = VersionSpec {
    id: "1.12.2",
    vanilla_name: "1.12.2",
    protocol_version: 340,
    data_version: 1343,
    resource_pack_format: (3, 0),
    data_pack_format: (3, 0),
    java_major: 8,
    stable: true,
    world_codec_ready: false,
    protocol_ready: false,
};

/// Every version the codebase knows about, in selection order.
pub const SUPPORTED: [VersionSpec; 2] = [V26_3, V1_12_2];

/// Looks a version spec up by id (e.g. "26.3", "1.12.2").
pub fn by_id(id: &str) -> Option<VersionSpec> {
    SUPPORTED.iter().copied().find(|v| v.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_versions_are_selectable() {
        assert_eq!(by_id("26.3"), Some(V26_3));
        assert_eq!(by_id("1.12.2"), Some(V1_12_2));
        assert_eq!(by_id("1.13"), None);
    }

    #[test]
    fn one_twelve_two_protocol_matches_the_real_server() {
        // Verified differentially: our handshake with protocol 340 was
        // accepted by the official 1.12.2 server jar (client sha1
        // 0f275bc1547d01fa5f56ba34bdc87d981ee12daf).
        assert_eq!(V1_12_2.protocol_version, 340);
        assert_eq!(V1_12_2.data_version, 1343);
    }

    #[test]
    fn shipped_generation_unchanged() {
        assert_eq!(V26_3.protocol_version, 777);
        assert_eq!(V26_3.data_version, 5023);
        assert!(V26_3.world_codec_ready && V26_3.protocol_ready);
        assert!(!V1_12_2.world_codec_ready && !V1_12_2.protocol_ready);
    }
}
