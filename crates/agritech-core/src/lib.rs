//! Pure Rust domain logic and generated catalogs for Agritech (AT2) 4.0.0.4.

mod catalog_gen;

pub use catalog_gen::{BLOCKS, FERTILIZERS, PLANTER_RECIPES, SOIL_MODIFIERS, SOIL_TAGS};

pub const MOD_ID: &str = "agritechtwo";
pub const MOD_VERSION: &str = "4.0.0";

// Exact Config.java defaults from agritechtwo-4.0.0.4+neoforge-mc-26.3.jar
pub const PLANTER_BASE_PROCESSING_TIME: i32 = 1200;
pub const CLOCHE_SPEED_MULTIPLIER: f32 = 1.15;
pub const CLOCHE_YIELD_MULTIPLIER: f32 = 1.10;
pub const RAISED_BED_SKY_DAY_SPEED_MULTIPLIER: f32 = 1.25;
pub const CRATE_PICKUP_INTERVAL_TICKS: u32 = 20;
pub const CRATE_PICKUP_RADIUS: i32 = 2;

// Exact inventory slot counts from BlockEntity constructors
pub const PLANTER_SLOTS: usize = 15; // 0: plant, 1: soil, 2: fertilizer, 3..15: outputs
pub const PLANTER_PLANT_SLOT: usize = 0;
pub const PLANTER_SOIL_SLOT: usize = 1;
pub const PLANTER_FERTILIZER_SLOT: usize = 2;
pub const PLANTER_OUTPUT_START: usize = 3;

pub const RAISED_BED_SLOTS: usize = 2; // 0: plant, 1: soil
pub const CRATE_SLOTS: usize = 54; // 9x6 storage grid

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    Planter,
    RaisedBed,
    Crate,
}

#[derive(Debug, Clone, Copy)]
pub struct BlockDef {
    pub id: &'static str,
    pub kind: BlockKind,
    pub is_terracotta: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct SoilTagDef {
    pub tag: &'static str,
    pub items: &'static [&'static str],
}

#[derive(Debug, Clone, Copy)]
pub struct FertilizerData {
    pub item_id: &'static str,
    pub speed_multiplier: f32,
    pub yield_multiplier: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct SoilModEntry {
    pub item_id: &'static str,
    pub growth_modifier: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct DropEntry {
    pub item: &'static str,
    pub min: u32,
    pub max: u32,
    pub chance: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct PlanterRecipe {
    pub seed: &'static str,
    pub is_tree: bool,
    pub soils: &'static [&'static str],
    pub drops: &'static [DropEntry],
}

pub fn bare_block_id(id: &str) -> &str {
    id.strip_prefix("agritechtwo:").unwrap_or(id)
}

pub fn block_def(id: &str) -> Option<&'static BlockDef> {
    let bare = bare_block_id(id);
    BLOCKS.iter().find(|b| b.id == bare)
}

pub fn block_kind(id: &str) -> Option<BlockKind> {
    block_def(id).map(|b| b.kind)
}

pub fn slots_for_kind(kind: BlockKind) -> usize {
    match kind {
        BlockKind::Planter => PLANTER_SLOTS,
        BlockKind::RaisedBed => RAISED_BED_SLOTS,
        BlockKind::Crate => CRATE_SLOTS,
    }
}

/// Normalize `essence_crops:<name>` (rebranded Horizon package of Mystical Agriculture)
/// to `mysticalagriculture:<name>` for catalog lookups so both namespaces work seamlessly.
pub fn normalize_ma_id(id: &str) -> std::borrow::Cow<'_, str> {
    if let Some(rest) = id.strip_prefix("essence_crops:") {
        std::borrow::Cow::Owned(format!("mysticalagriculture:{rest}"))
    } else {
        std::borrow::Cow::Borrowed(id)
    }
}

pub fn soil_modifier(item_id: &str) -> Option<f32> {
    let norm = normalize_ma_id(item_id);
    SOIL_MODIFIERS
        .iter()
        .find(|s| s.item_id == norm.as_ref())
        .map(|s| s.growth_modifier)
}

pub fn fertilizer_data(item_id: &str) -> Option<&'static FertilizerData> {
    let norm = normalize_ma_id(item_id);
    FERTILIZERS.iter().find(|f| f.item_id == norm.as_ref())
}

pub fn find_recipe(seed_id: &str) -> Option<&'static PlanterRecipe> {
    let norm = normalize_ma_id(seed_id);
    PLANTER_RECIPES.iter().find(|r| r.seed == norm.as_ref())
}

pub fn soil_matches_spec(spec: &str, soil_id: &str) -> bool {
    let norm = normalize_ma_id(soil_id);
    let soil = norm.as_ref();
    if spec.starts_with('#') {
        SOIL_TAGS
            .iter()
            .find(|t| t.tag == spec)
            .is_some_and(|t| t.items.contains(&soil))
    } else {
        spec == soil
    }
}

pub fn is_any_farmland(soil_id: &str) -> bool {
    let norm = normalize_ma_id(soil_id);
    matches!(
        norm.as_ref(),
        "minecraft:farmland"
            | "farmersdelight:rich_soil_farmland"
            | "mysticalagriculture:inferium_farmland"
            | "mysticalagriculture:prudentium_farmland"
            | "mysticalagriculture:tertium_farmland"
            | "mysticalagriculture:imperium_farmland"
            | "mysticalagriculture:supremium_farmland"
    )
}

pub fn is_valid_soil_for_recipe(recipe: &PlanterRecipe, soil_id: &str) -> bool {
    if recipe.soils.iter().any(|spec| soil_matches_spec(spec, soil_id)) {
        return true;
    }
    // Full Mystical Agriculture / Essence Crops integration: allow every MA seed (tiers 1..5)
    // to grow on vanilla farmland, Farmer's Delight rich soil farmland, or any essence farmland.
    // Higher-tier essence farmlands still provide much faster growth via `soil_modifier`.
    let is_ma = recipe.seed.starts_with("mysticalagriculture:")
        || recipe.seed.starts_with("essence_crops:")
        || recipe.soils.iter().any(|s| s.starts_with("#agritechtwo:ma_tier"));
    if is_ma && is_any_farmland(soil_id) {
        return true;
    }
    false
}

pub fn is_valid_seed_soil(seed_id: &str, soil_id: &str) -> bool {
    find_recipe(seed_id).is_some_and(|r| is_valid_soil_for_recipe(r, soil_id))
}

pub fn is_valid_soil_for_any_recipe(soil_id: &str) -> bool {
    let norm = normalize_ma_id(soil_id);
    let soil = norm.as_ref();
    SOIL_TAGS.iter().any(|t| t.items.contains(&soil))
        || PLANTER_RECIPES
            .iter()
            .any(|r| is_valid_soil_for_recipe(r, soil))
}

/// Exact effective processing time in ticks matching PlanterBlockEntity / RaisedBedBlockEntity.
pub fn effective_processing_time(
    soil_mod: f32,
    fertilizer_speed: f32,
    cloche_speed: f32,
    sky_day_mod: f32,
) -> i32 {
    let combined = (soil_mod * fertilizer_speed * cloche_speed * sky_day_mod).max(0.05);
    let ticks = (PLANTER_BASE_PROCESSING_TIME as f32 / combined).round() as i32;
    ticks.max(1)
}

/// Growth stage (0..=7) matching Planter/RaisedBed render stages.
pub fn growth_stage(progress_pct: i32) -> i32 {
    ((progress_pct.clamp(0, 100) * 7) / 100).clamp(0, 7)
}

/// Right-click with a Hoe tills dirt-like soils inside a Planter/Raised Bed into farmland.
pub fn till_soil(soil_id: &str) -> Option<&'static str> {
    match soil_id {
        "minecraft:dirt"
        | "minecraft:grass_block"
        | "minecraft:coarse_dirt"
        | "minecraft:rooted_dirt" => Some("minecraft:farmland"),
        "farmersdelight:rich_soil" => Some("farmersdelight:rich_soil_farmland"),
        _ => None,
    }
}

/// Simple deterministic xorshift64 RNG for WASM-safe drop rolling (no extra crate deps).
#[derive(Debug, Clone, Copy)]
pub struct MiniRng(pub u64);

impl MiniRng {
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0.max(0x9E37_79B9_7F4A_7C15);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    pub fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }

    pub fn next_range(&mut self, min: u32, max: u32) -> u32 {
        if max <= min {
            return min;
        }
        let span = (max - min + 1) as u64;
        min + (self.next_u64() % span) as u32
    }
}

/// Roll harvest drops with combined fertilizer + cloche yield multiplier.
pub fn roll_drops(
    recipe: &PlanterRecipe,
    yield_multiplier: f32,
    rng: &mut MiniRng,
) -> Vec<(&'static str, u32)> {
    let mut out = Vec::new();
    let mult = yield_multiplier.max(0.1);
    for entry in recipe.drops {
        if entry.chance >= 1.0 || rng.next_f32() < entry.chance {
            let base = rng.next_range(entry.min, entry.max);
            let scaled = (base as f32 * mult).round() as u32;
            let count = scaled.max(1);
            out.push((entry.item, count));
        }
    }
    out
}

/// Parse persisted key-value state for a world (cloche flags, crate vacuum toggles, growth ticks).
#[derive(Debug, Default, Clone)]
pub struct PersistedState {
    pub planters: std::collections::BTreeMap<[i32; 3], PlanterMeta>,
    pub crates: std::collections::BTreeMap<[i32; 3], bool>, // true = collecting
    pub raised_beds: std::collections::BTreeMap<[i32; 3], i32>, // growth_ticks
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PlanterMeta {
    pub cloche_installed: bool,
    pub growth_ticks: i32,
    pub fert_uses_left: u16,
    pub fert_speed: f32,
    pub fert_yield: f32,
}

impl PersistedState {
    pub fn encode_tsv(&self) -> String {
        let mut s = String::new();
        for (pos, m) in &self.planters {
            s.push_str(&format!(
                "P\t{}\t{}\t{}\t{}\t{}\t{}\t{:.4}\t{:.4}\n",
                pos[0],
                pos[1],
                pos[2],
                u8::from(m.cloche_installed),
                m.growth_ticks,
                m.fert_uses_left,
                m.fert_speed,
                m.fert_yield
            ));
        }
        for (pos, collecting) in &self.crates {
            s.push_str(&format!(
                "C\t{}\t{}\t{}\t{}\n",
                pos[0],
                pos[1],
                pos[2],
                u8::from(*collecting)
            ));
        }
        for (pos, ticks) in &self.raised_beds {
            s.push_str(&format!("R\t{}\t{}\t{}\t{}\n", pos[0], pos[1], pos[2], ticks));
        }
        s
    }

    pub fn decode_tsv(text: &str) -> Self {
        let mut st = Self::default();
        for line in text.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() < 5 {
                continue;
            }
            let (Ok(x), Ok(y), Ok(z)) = (
                parts[1].parse::<i32>(),
                parts[2].parse::<i32>(),
                parts[3].parse::<i32>(),
            ) else {
                continue;
            };
            match parts[0] {
                "P" if parts.len() >= 9 => {
                    let cloche = parts[4] == "1";
                    let ticks = parts[5].parse::<i32>().unwrap_or(0);
                    let uses = parts[6].parse::<u16>().unwrap_or(0);
                    let spd = parts[7].parse::<f32>().unwrap_or(1.0);
                    let yld = parts[8].parse::<f32>().unwrap_or(1.0);
                    st.planters.insert(
                        [x, y, z],
                        PlanterMeta {
                            cloche_installed: cloche,
                            growth_ticks: ticks,
                            fert_uses_left: uses,
                            fert_speed: spd,
                            fert_yield: yld,
                        },
                    );
                }
                "C" => {
                    st.crates.insert([x, y, z], parts[4] != "0");
                }
                "R" => {
                    let ticks = parts[4].parse::<i32>().unwrap_or(0);
                    st.raised_beds.insert([x, y, z], ticks);
                }
                _ => {}
            }
        }
        st
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_counts_match_jar() {
        assert_eq!(BLOCKS.len(), 56);
        let planters = BLOCKS.iter().filter(|b| b.kind == BlockKind::Planter).count();
        let beds = BLOCKS.iter().filter(|b| b.kind == BlockKind::RaisedBed).count();
        let crates = BLOCKS.iter().filter(|b| b.kind == BlockKind::Crate).count();
        assert_eq!(planters, 30);
        assert_eq!(beds, 13);
        assert_eq!(crates, 13);
        assert!(PLANTER_RECIPES.len() >= 800);
        assert_eq!(SOIL_TAGS.len(), 18);
    }

    #[test]
    fn config_math_matches_java_defaults() {
        // Default farmland (0.5), no fertilizer, no cloche => 1200 / 0.5 = 2400 ticks
        assert_eq!(effective_processing_time(0.5, 1.0, 1.0, 1.0), 2400);
        // Bone meal (1.2) + Cloche (1.15) on farmland (0.5)
        let t = effective_processing_time(0.5, 1.2, CLOCHE_SPEED_MULTIPLIER, 1.0);
        assert_eq!(t, 1739);
        // Raised bed sky day bonus (1.25) on farmland (0.5)
        let rb = effective_processing_time(0.5, 1.0, 1.0, RAISED_BED_SKY_DAY_SPEED_MULTIPLIER);
        assert_eq!(rb, 1920);
    }

    #[test]
    fn soil_and_fertilizer_lookups() {
        assert_eq!(soil_modifier("minecraft:farmland"), Some(0.5));
        assert_eq!(soil_modifier("minecraft:dirt"), Some(0.475));
        assert_eq!(soil_modifier("mysticalagriculture:supremium_farmland"), Some(1.5));
        let bm = fertilizer_data("minecraft:bone_meal").expect("bone meal");
        assert!((bm.speed_multiplier - 1.2).abs() < 0.001);
        assert!((bm.yield_multiplier - 1.2).abs() < 0.001);
        assert_eq!(till_soil("minecraft:dirt"), Some("minecraft:farmland"));
        assert_eq!(till_soil("farmersdelight:rich_soil"), Some("farmersdelight:rich_soil_farmland"));
    }

    #[test]
    fn seed_soil_validation_and_drops() {
        assert!(is_valid_seed_soil("minecraft:wheat_seeds", "minecraft:farmland")
            || is_valid_seed_soil("minecraft:allium", "minecraft:dirt"));
        assert!(is_valid_seed_soil("minecraft:acacia_sapling", "minecraft:dirt"));
        let r = find_recipe("minecraft:acacia_sapling").expect("acacia sapling recipe");
        let mut rng = MiniRng(42);
        let drops = roll_drops(r, CLOCHE_YIELD_MULTIPLIER, &mut rng);
        assert!(!drops.is_empty());
        assert_eq!(drops[0].0, "minecraft:acacia_log");
    }

    #[test]
    fn all_mystical_agriculture_seeds_work_on_any_farmland() {
        let ma_recipes: Vec<_> = PLANTER_RECIPES
            .iter()
            .filter(|r| r.seed.starts_with("mysticalagriculture:"))
            .collect();
        assert!(ma_recipes.len() >= 136);
        let farmlands = [
            "minecraft:farmland",
            "farmersdelight:rich_soil_farmland",
            "mysticalagriculture:inferium_farmland",
            "mysticalagriculture:prudentium_farmland",
            "mysticalagriculture:tertium_farmland",
            "mysticalagriculture:imperium_farmland",
            "mysticalagriculture:supremium_farmland",
        ];
        for r in ma_recipes {
            for soil in farmlands {
                assert!(
                    is_valid_seed_soil(r.seed, soil),
                    "expected {} to grow on {}",
                    r.seed,
                    soil
                );
            }
        }
    }

    #[test]
    fn essence_crops_namespace_aliases_work() {
        assert!(find_recipe("essence_crops:amethyst_seeds").is_some());
        assert!(find_recipe("essence_crops:diamond_seeds").is_some());
        assert!(is_valid_seed_soil(
            "essence_crops:amethyst_seeds",
            "essence_crops:inferium_farmland"
        ));
        assert!(is_valid_seed_soil(
            "essence_crops:diamond_seeds",
            "essence_crops:supremium_farmland"
        ));
        assert!(is_valid_soil_for_any_recipe("essence_crops:prudentium_farmland"));
        assert!(is_valid_soil_for_any_recipe("essence_crops:imperium_farmland"));
        assert_eq!(soil_modifier("essence_crops:supremium_farmland"), Some(1.5));
        assert!(fertilizer_data("essence_crops:mystical_fertilizer").is_some());
        assert!(fertilizer_data("essence_crops:fertilized_essence").is_some());
    }

    #[test]
    fn tsv_roundtrip() {
        let mut st = PersistedState::default();
        st.planters.insert(
            [10, 64, -5],
            PlanterMeta {
                cloche_installed: true,
                growth_ticks: 450,
                fert_uses_left: 3,
                fert_speed: 1.2,
                fert_yield: 1.2,
            },
        );
        st.crates.insert([10, 63, -5], false);
        st.raised_beds.insert([12, 64, -5], 120);
        let decoded = PersistedState::decode_tsv(&st.encode_tsv());
        assert_eq!(decoded.planters.get(&[10, 64, -5]).unwrap().cloche_installed, true);
        assert_eq!(decoded.planters.get(&[10, 64, -5]).unwrap().growth_ticks, 450);
        assert_eq!(decoded.crates.get(&[10, 63, -5]), Some(&false));
        assert_eq!(decoded.raised_beds.get(&[12, 64, -5]), Some(&120));
    }
}
