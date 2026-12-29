//! Unsaved 3D `minecraft:item_display` rendering for Agritech Planters and Raised Beds.
//!
//! Renders soil, growing crop/sapling, and optional Cloche Dome above Planters and Raised Beds
//! using Horizon's `minecraft:item_display` entities tagged with [`DISPLAY_TAG`] and marked
//! unsaved (`entity.set_saved(host, false)`) so world reloads never leave ghost entities behind.

use mod_api::{
    Billboard, Compound, DisplayRef, EntityRef, Identifier, ItemDisplayContext, ItemStack,
    LevelRef, ServerHost, Transformation,
};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// Primary entity tag applied to every `minecraft:item_display` managed by this module.
pub const DISPLAY_TAG: &str = "agritech_display";

const ITEM_DISPLAY_KIND: &str = "minecraft:item_display";
const CLOCHE_ITEM_ID: &str = "agritechtwo:cloche_dome";
const DEFAULT_VIEW_RANGE: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum SlotKind {
    Soil,
    Plant,
    Cloche,
}

impl SlotKind {
    fn tag(self) -> &'static str {
        match self {
            SlotKind::Soil => "agritech_display_soil",
            SlotKind::Plant => "agritech_display_plant",
            SlotKind::Cloche => "agritech_display_cloche",
        }
    }
}

struct CachedDisplay {
    entity_id: u32,
    item_id: String,
    stage_key: u32,
}

#[derive(Default)]
struct DisplayState {
    entries: BTreeMap<([i32; 3], SlotKind), CachedDisplay>,
}

static DISPLAY_STATE: Mutex<Option<DisplayState>> = Mutex::new(None);

fn with_state<R>(f: impl FnOnce(&mut DisplayState) -> R) -> R {
    let mut guard = DISPLAY_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.get_or_insert_with(DisplayState::default);
    f(state)
}

/// Clear all cached display entity mappings on world close (`WorldCloseFinal | WorldCloseFailed`).
pub fn clear_runtime_state() {
    let mut guard = DISPLAY_STATE.lock().unwrap_or_else(|e| e.into_inner());
    *guard = None;
}

fn search_bounds(pos: [i32; 3]) -> ([f64; 3], [f64; 3]) {
    let min = [pos[0] as f64 + 0.05, pos[1] as f64, pos[2] as f64 + 0.05];
    let max = [
        pos[0] as f64 + 0.95,
        pos[1] as f64 + 1.8,
        pos[2] as f64 + 0.95,
    ];
    (min, max)
}

fn make_display_stack(host: &dyn ServerHost, item_id: &str) -> Option<ItemStack> {
    let ident = Identifier::parse(item_id).ok()?;
    let key = host.item_key(&ident)?;
    ItemStack::new(key, 1)
}

fn has_tag(host: &dyn ServerHost, entity: EntityRef, tag: &str) -> bool {
    let is_display = entity.kind(host).map(|k| k.id(host)).as_deref() == Some(ITEM_DISPLAY_KIND);
    if !is_display {
        return false;
    }
    entity
        .tags(host)
        .map(|tags| tags.iter().any(|t| t == tag))
        .unwrap_or(false)
}

fn find_slot_displays(
    host: &dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    slot: SlotKind,
) -> Option<Vec<EntityRef>> {
    let (min, max) = search_bounds(pos);
    let slot_tag = slot.tag();
    let entities = level.entities_in(host, min, max)?;
    Some(
        entities
            .into_iter()
            .filter(|e| has_tag(host, *e, DISPLAY_TAG) && has_tag(host, *e, slot_tag))
            .collect(),
    )
}

fn discard_slot_in_level(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], slot: SlotKind) {
    if let Some(prev) = with_state(|s| s.entries.remove(&(pos, slot))) {
        if let Some(entity) = host.entity(prev.entity_id) {
            let _ = entity.discard(host);
        }
    }
    if let Some(found) = find_slot_displays(host, level, pos, slot) {
        for entity in found {
            let _ = entity.discard(host);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn configure_display(
    host: &mut dyn ServerHost,
    entity: EntityRef,
    display: DisplayRef,
    slot: SlotKind,
    stack: ItemStack,
    translation: [f32; 3],
    scale: [f32; 3],
    billboard: Billboard,
    context: ItemDisplayContext,
) {
    let _ = entity.add_tag(host, DISPLAY_TAG);
    let _ = entity.add_tag(host, slot.tag());
    let _ = entity.set_saved(host, false);
    let _ = display.set_item(host, Some(stack));
    let _ = display.set_item_context(host, context);
    let _ = display.set_billboard(host, billboard);
    let _ = display.set_transformation(
        host,
        Transformation {
            translation,
            left_rotation: [0.0, 0.0, 0.0, 1.0],
            scale,
            right_rotation: [0.0, 0.0, 0.0, 1.0],
        },
    );
    let _ = display.set_view_range(host, DEFAULT_VIEW_RANGE);
    let _ = display.set_shadow_radius(host, 0.0);
    let _ = display.set_shadow_strength(host, 0.0);
    let _ = display.set_width(host, 1.0);
    let _ = display.set_height(host, 1.0);
}

#[allow(clippy::too_many_arguments)]
fn sync_slot(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    slot: SlotKind,
    item_id: Option<&str>,
    stage_key: u32,
    base_y: f64,
    translation: [f32; 3],
    scale: [f32; 3],
    billboard: Billboard,
    context: ItemDisplayContext,
) {
    let Some(item_id) = item_id.filter(|id| !id.is_empty()) else {
        discard_slot_in_level(host, level, pos, slot);
        return;
    };

    // Fast path: cached entity is live and matches item + quantized stage.
    let cached_hit = with_state(|s| {
        s.entries
            .get(&(pos, slot))
            .map(|c| (c.entity_id, c.item_id == item_id && c.stage_key == stage_key))
    });
    if let Some((entity_id, unchanged)) = cached_hit {
        if let Some(entity) = host.entity(entity_id) {
            if host.entity_is_valid(entity) && entity.added_to_level(host) {
                if unchanged {
                    return;
                }
                if let Some(display) = host.display(entity) {
                    if let Some(stack) = make_display_stack(host, item_id) {
                        configure_display(
                            host,
                            entity,
                            display,
                            slot,
                            stack,
                            translation,
                            scale,
                            billboard,
                            context,
                        );
                        with_state(|s| {
                            s.entries.insert(
                                (pos, slot),
                                CachedDisplay {
                                    entity_id,
                                    item_id: item_id.to_owned(),
                                    stage_key,
                                },
                            );
                        });
                        return;
                    }
                }
            }
        }
    }

    let Some(stack) = make_display_stack(host, item_id) else {
        discard_slot_in_level(host, level, pos, slot);
        return;
    };

    // Adopt any existing tagged display for this slot and discard duplicates.
    let Some(found) = find_slot_displays(host, level, pos, slot) else {
        return;
    };
    let cached_id = cached_hit.map(|(id, _)| id);
    let mut keeper: Option<(EntityRef, DisplayRef)> = None;
    for entity in found {
        let preferred = cached_id == Some(entity.id());
        if keeper.is_none() || preferred {
            if let Some(display) = host.display(entity) {
                if let Some((prev, _)) = keeper.replace((entity, display)) {
                    let _ = prev.discard(host);
                }
                continue;
            }
        }
        let _ = entity.discard(host);
    }

    if let Some((entity, display)) = keeper {
        configure_display(
            host,
            entity,
            display,
            slot,
            stack,
            translation,
            scale,
            billboard,
            context,
        );
        with_state(|s| {
            s.entries.insert(
                (pos, slot),
                CachedDisplay {
                    entity_id: entity.id(),
                    item_id: item_id.to_owned(),
                    stage_key,
                },
            );
        });
        return;
    }

    if let Some(old_id) = cached_id {
        if let Some(old_entity) = host.entity(old_id) {
            let _ = old_entity.discard(host);
        }
        with_state(|s| {
            s.entries.remove(&(pos, slot));
        });
    }

    let Some(dimension) = level.dimension().id(host) else {
        return;
    };
    let world_pos = [pos[0] as f64 + 0.5, pos[1] as f64 + base_y, pos[2] as f64 + 0.5];
    let Some(entity_id) = host.summon(&dimension, ITEM_DISPLAY_KIND, world_pos, Compound::new())
    else {
        return;
    };
    let Some(entity) = host.entity(entity_id) else {
        return;
    };
    let Some(display) = host.display(entity) else {
        let _ = entity.discard(host);
        return;
    };

    configure_display(
        host,
        entity,
        display,
        slot,
        stack,
        translation,
        scale,
        billboard,
        context,
    );
    with_state(|s| {
        s.entries.insert(
            (pos, slot),
            CachedDisplay {
                entity_id,
                item_id: item_id.to_owned(),
                stage_key,
            },
        );
    });
}

/// Synchronize the 3D soil, growing crop/sapling, and optional Cloche Dome displays for a Planter.
pub fn sync_planter_display(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    soil_id: Option<&str>,
    seed_id: Option<&str>,
    progress_pct: i32,
    has_cloche: bool,
) {
    let pct = progress_pct.clamp(0, 100);
    let frac = pct as f32 / 100.0;
    let plant_scale = 0.22 + 0.48 * frac;
    let plant_y_offset = 0.08 * frac;

    sync_slot(
        host,
        level,
        pos,
        SlotKind::Soil,
        soil_id,
        0,
        0.50,
        [0.0, 0.0, 0.0],
        [0.64, 0.14, 0.64],
        Billboard::Fixed,
        ItemDisplayContext::Fixed,
    );
    sync_slot(
        host,
        level,
        pos,
        SlotKind::Plant,
        seed_id,
        pct as u32,
        0.72,
        [0.0, plant_y_offset, 0.0],
        [plant_scale, plant_scale, plant_scale],
        Billboard::Vertical,
        ItemDisplayContext::Ground,
    );
    sync_slot(
        host,
        level,
        pos,
        SlotKind::Cloche,
        has_cloche.then_some(CLOCHE_ITEM_ID),
        u32::from(has_cloche),
        0.96,
        [0.0, 0.0, 0.0],
        [0.78, 0.78, 0.78],
        Billboard::Fixed,
        ItemDisplayContext::Fixed,
    );
}

/// Synchronize the 3D flat soil and growing crop/sapling displays for a Raised Bed.
pub fn sync_raised_bed_display(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    soil_id: Option<&str>,
    seed_id: Option<&str>,
    progress_pct: i32,
) {
    let pct = progress_pct.clamp(0, 100);
    let frac = pct as f32 / 100.0;
    let plant_scale = 0.22 + 0.48 * frac;
    let plant_y_offset = 0.08 * frac;

    sync_slot(
        host,
        level,
        pos,
        SlotKind::Soil,
        soil_id,
        0,
        0.22,
        [0.0, 0.0, 0.0],
        [0.86, 0.18, 0.86],
        Billboard::Fixed,
        ItemDisplayContext::Fixed,
    );
    sync_slot(
        host,
        level,
        pos,
        SlotKind::Plant,
        seed_id,
        pct as u32,
        0.44,
        [0.0, plant_y_offset, 0.0],
        [plant_scale, plant_scale, plant_scale],
        Billboard::Vertical,
        ItemDisplayContext::Ground,
    );
}

/// Remove all cached and lingering tagged `minecraft:item_display` entities at `pos`.
pub fn remove_displays_at(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    for slot in [SlotKind::Soil, SlotKind::Plant, SlotKind::Cloche] {
        if let Some(prev) = with_state(|s| s.entries.remove(&(pos, slot))) {
            if let Some(entity) = host.entity(prev.entity_id) {
                let _ = entity.discard(host);
            }
        }
    }
    let (min, max) = search_bounds(pos);
    if let Some(entities) = level.entities_in(host, min, max) {
        for entity in entities {
            if has_tag(host, entity, DISPLAY_TAG) {
                let _ = entity.discard(host);
            }
        }
    }
}
