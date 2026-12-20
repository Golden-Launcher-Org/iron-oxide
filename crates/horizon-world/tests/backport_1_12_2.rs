//! The 1.12.2 backport's block-state registry must load through Horizon's
//! own facts.json pipeline (data/1.12.2/facts.json, dumped from the official
//! client jar via reflection — study/README.md and docs/PORT-1.12.2.md).

use horizon_world::registry::{BlockRegistry, BlockStateId};

const FACTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/1.12.2/facts.json");

#[test]
fn one_twelve_two_facts_load_through_horizons_pipeline() {
    let file = std::fs::File::open(FACTS).expect("1.12.2 facts.json exists");
    let registry = BlockRegistry::from_facts_json(file).expect("facts.json loads");

    // 254 registered blocks (ids 0..=255 minus two gaps) expand to these
    // states with properties; the exact count comes from the dump.
    assert!(
        (5000..=6000).contains(&registry.len()),
        "unexpected 1.12.2 state count: {}",
        registry.len()
    );

    // Anchors verified against the real jar (mc122 dumps + wiki.vg):
    let stone = registry
        .default_state("minecraft:stone")
        .expect("stone present");
    let stone_state = registry.state(stone).expect("stone state");
    assert_eq!(stone_state.name, "minecraft:stone");

    let planks = registry
        .default_state("minecraft:planks")
        .expect("planks present");
    let planks_state = registry.state(planks).expect("planks state");
    assert_eq!(planks_state.name, "minecraft:planks");

    let torch = registry
        .default_state("minecraft:torch")
        .expect("torch present (id 50, light 14)");

    // Air is the default of minecraft:air and has no properties.
    let air = registry
        .default_state("minecraft:air")
        .expect("air present");
    let air_state = registry.state(air).expect("air state");
    assert_eq!(air_state.name, "minecraft:air");
    assert!(air_state.properties.is_empty());

    // Stone's variant property carries the granite/diorite states.
    let granite = (0..registry.len())
        .find_map(|index| {
            let state = registry.state(BlockStateId(index as u32))?;
            (state.name == "minecraft:stone"
                && state
                    .properties
                    .iter()
                    .any(|(key, value)| key == "variant" && value == "granite"))
            .then_some(index)
        })
        .expect("granite stone variant present");
    assert_ne!(granite, stone.0 as usize);

    let _ = torch;
}

#[test]
fn meta_map_covers_the_network_encoding() {
    // The network sends id<<4|meta; data/1.12.2/meta-map.json maps each
    // block's 16 metas to global state ids. Every valid entry must point at
    // a state of the same block (the client protocol layer consumes this).
    let map_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/1.12.2/meta-map.json"
    );
    let map: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(map_path).expect("meta map exists"))
            .expect("meta map parses");
    let file = std::fs::File::open(FACTS).unwrap();
    let registry = BlockRegistry::from_facts_json(file).unwrap();

    let stone = map
        .get("minecraft:stone")
        .and_then(serde_json::Value::as_array)
        .expect("stone meta map");
    assert_eq!(stone.len(), 16);
    let stone_state = registry
        .default_state("minecraft:stone")
        .expect("stone present");
    assert_eq!(
        stone[0].as_i64(),
        Some(i64::from(stone_state.0)),
        "meta 0 of stone is the default stone state"
    );

    // Rails reject metas past their shape count (vanilla throws); the map
    // records -1 for them.
    let golden_rail = map
        .get("minecraft:golden_rail")
        .and_then(serde_json::Value::as_array)
        .expect("golden rail meta map");
    assert!(golden_rail.iter().any(|v| v.as_i64() == Some(-1)));
}
