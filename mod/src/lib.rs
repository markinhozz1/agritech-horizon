//! Horizon WASM implementation of Agritech (AT2) 4.0.0.4 (`agritechtwo`).
//!
//! Full parity with `agritechtwo-4.0.0.4+neoforge-mc-26.3.jar`:
//! - 30 Planters (13 wood + 17 terracotta): 15-slot automated crop/tree grower with
//!   soil speed modifiers, fertilizer slot, Cloche Dome attachment (+15% speed, +10% yield),
//!   hoe tilling of soil inside slot 1, and auto-harvest into 12 output slots.
//! - 13 Raised Beds (13 wood): 2-slot manual grower with 1.25x sky/daylight bonus,
//!   right-click fertilizer boost, and right-click harvest dropping into the world.
//! - 13 Crates (13 wood): 54-slot vacuum storage pulling item entities within 2 blocks
//!   every 20 ticks (toggleable via shift-right-click or `/agritech toggle`).
//! - 1 Cloche Dome item (`agritechtwo:cloche_dome`).
//! - 844 Planter/Raised Bed recipes (628 crop + 216 tree), 18 soil tags, 91 soil modifiers,
//!   and 8 fertilizer definitions (vanilla + Mystical Agriculture + Farmer's Delight + Cobblemon).

mod bed_crate_ops;
mod crafting;
mod gui_draw;
mod planter_ops;
mod world_display;

use agritech_core::{
    BLOCKS, BlockKind, CLOCHE_SPEED_MULTIPLIER, CLOCHE_YIELD_MULTIPLIER,
    CRATE_PICKUP_INTERVAL_TICKS, CRATE_PICKUP_RADIUS, CRATE_SLOTS, FERTILIZERS, MOD_ID,
    MOD_VERSION, MiniRng, PLANTER_FERTILIZER_SLOT, PLANTER_OUTPUT_START, PLANTER_PLANT_SLOT,
    PLANTER_RECIPES, PLANTER_SLOTS, PLANTER_SOIL_SLOT, PersistedState, RAISED_BED_SLOTS,
    SOIL_MODIFIERS, SOIL_TAGS, block_kind, effective_processing_time, fertilizer_data,
    find_recipe, growth_stage, is_valid_seed_soil, is_valid_soil_for_any_recipe, roll_drops,
    soil_modifier,
};
use mod_api::{
    BlockEntityPart, BlockEntityTickEvent, BlockEntityTickReply, BlockEntityTicksEvent, BlockPart,
    ClientHost, Command, CommandArgumentValue, ConfigPath, Flow, Hooks, Host, HostSide,
    Identifier, InteractionResult, ItemStack, MenuContainer, MenuPart, MenuSlotRulesEvent,
    ModContainer, PlayerDestroyedBlockEvent, RegisterCommandsEvent, Registrar,
    RegistrationContext, RunModCommandEvent, Screen, ScreenDrawV2Event, ScreenEvent, ServerHost,
    ServerStoppingEvent, ServerTickEvent, ServerTickPhase, Text, UseItemOnBlockEvent,
    UseWithoutItemEvent, WorldLifecycleEvent, WorldPhase,
};
use std::collections::BTreeMap;
use std::sync::Mutex;

const STATE_FILE: &str = "agritechtwo_state.tsv";

#[derive(Default, Clone, Copy)]
struct LiveUiSnapshot {
    pct: i32,
    has_cloche: bool,
    has_fertilizer: bool,
    sky_boost: bool,
    collecting: bool,
}

#[derive(Default)]
struct Runtime {
    loaded: bool,
    dirty: bool,
    state: PersistedState,
    live_ui: BTreeMap<[i32; 3], LiveUiSnapshot>,
    rng_seed: u64,
    tick_count: u64,
}

static RUNTIME: Mutex<Option<Runtime>> = Mutex::new(None);

fn with_rt<R>(f: impl FnOnce(&mut Runtime) -> R) -> R {
    let mut guard = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
    let rt = guard.get_or_insert_with(|| Runtime {
        rng_seed: 0xA617_EC47_0000_0001,
        ..Runtime::default()
    });
    f(rt)
}

fn ensure_loaded(host: &mut dyn ServerHost) {
    let already = with_rt(|rt| rt.loaded);
    if already {
        return;
    }
    let decoded = ConfigPath::new(STATE_FILE)
        .ok()
        .and_then(|cp| host.world_data_files().read(&cp).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .map(|s| PersistedState::decode_tsv(&s))
        .unwrap_or_default();
    with_rt(|rt| {
        rt.state = decoded;
        rt.loaded = true;
        rt.dirty = false;
    });
}

fn flush_state(host: &mut dyn ServerHost) {
    let payload = with_rt(|rt| {
        if !rt.dirty {
            return None;
        }
        rt.dirty = false;
        Some(rt.state.encode_tsv())
    });
    if let Some(tsv) = payload {
        if let Ok(cp) = ConfigPath::new(STATE_FILE) {
            let _ = host.world_data_files().write(&cp, tsv.as_bytes());
        }
    }
}

fn lookup_item_key(host: &dyn ServerHost, item_id: &str) -> Option<mod_api::ItemKey> {
    if let Ok(ident) = Identifier::parse(item_id) {
        if let Some(key) = host.item_key(&ident) {
            return Some(key);
        }
    }
    // Fallback between `mysticalagriculture:` and rebranded `essence_crops:` namespaces.
    let alt = if let Some(rest) = item_id.strip_prefix("mysticalagriculture:") {
        Some(format!("essence_crops:{rest}"))
    } else {
        item_id
            .strip_prefix("essence_crops:")
            .map(|rest| format!("mysticalagriculture:{rest}"))
    };
    let alt_id = alt?;
    let ident = Identifier::parse(&alt_id).ok()?;
    host.item_key(&ident)
}

fn make_stack(host: &dyn ServerHost, item_id: &str, count: u32) -> Option<ItemStack> {
    let key = lookup_item_key(host, item_id)?;
    let mut stack = ItemStack::of(key);
    let _ = stack.set_count(count.max(1));
    Some(stack)
}

fn insert_into_slots(
    host: &dyn ServerHost,
    slots: &mut [Option<ItemStack>],
    start: usize,
    item_id: &str,
    mut amount: u32,
) -> u32 {
    if amount == 0 || start >= slots.len() {
        return 0;
    }
    let Some(key) = lookup_item_key(host, item_id) else {
        return 0;
    };
    let max_stack = host.max_stack_size(key).unwrap_or(64).max(1);
    let mut inserted = 0u32;

    // Pass 1: merge with matching partial stacks
    for slot in &mut slots[start..] {
        if amount == 0 {
            break;
        }
        if let Some(existing) = slot {
            if existing.item() == key && existing.count() < max_stack {
                let room = max_stack - existing.count();
                let take = room.min(amount);
                let _ = existing.grow(take);
                amount -= take;
                inserted += take;
            }
        }
    }

    // Pass 2: fill empty slots
    for slot in &mut slots[start..] {
        if amount == 0 {
            break;
        }
        if slot.is_none() {
            let take = max_stack.min(amount);
            let mut st = ItemStack::of(key);
            let _ = st.set_count(take.max(1));
            *slot = Some(st);
            amount -= take;
            inserted += take;
        }
    }

    inserted
}

fn is_hoe(host: &dyn ServerHost, stack: &ItemStack) -> bool {
    let id = stack.item().id(host);
    if id.ends_with("_hoe") {
        return true;
    }
    let tags = host.tags();
    Identifier::parse("minecraft:hoes")
        .ok()
        .and_then(|ident| tags.key(&ident))
        .is_some_and(|key| tags.is_in_tag(stack.item(), key) == Some(true))
}

#[derive(Default)]
struct Mod;

struct PlanterBe;
struct RaisedBedBe;
struct CrateBe;
struct AgritechMenu;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        let planter_ids: Vec<&'static str> = BLOCKS
            .iter()
            .filter(|b| b.kind == BlockKind::Planter)
            .map(|b| b.id)
            .collect();
        let raised_bed_ids: Vec<&'static str> = BLOCKS
            .iter()
            .filter(|b| b.kind == BlockKind::RaisedBed)
            .map(|b| b.id)
            .collect();
        let crate_ids: Vec<&'static str> = BLOCKS
            .iter()
            .filter(|b| b.kind == BlockKind::Crate)
            .map(|b| b.id)
            .collect();

        // Register BlockEntityTypes (block_entity_part auto-attaches BlockPart — never call block_part!)
        let planter_kind = registrar
            .block_entity_type("planter")
            .blocks(&planter_ids)
            .build();
        registrar
            .block_entity_part(&planter_kind, PlanterBe)
            .expect("register planter block entity");

        let rb_kind = registrar
            .block_entity_type("raised_bed")
            .blocks(&raised_bed_ids)
            .build();
        registrar
            .block_entity_part(&rb_kind, RaisedBedBe)
            .expect("register raised bed block entity");

        let crate_kind = registrar
            .block_entity_type("crate")
            .blocks(&crate_ids)
            .build();
        registrar
            .block_entity_part(&crate_kind, CrateBe)
            .expect("register crate block entity");

        // Containers & menu slot rules
        for b in BLOCKS {
            let full_id = format!("{MOD_ID}:{}", b.id);
            let block_key = registrar.block_key(&full_id);
            let container = match b.kind {
                BlockKind::Planter => {
                    let outputs: Vec<usize> = (PLANTER_OUTPUT_START..PLANTER_SLOTS).collect();
                    let inputs = vec![
                        PLANTER_PLANT_SLOT,
                        PLANTER_SOIL_SLOT,
                        PLANTER_FERTILIZER_SLOT,
                    ];
                    ModContainer {
                        slots: PLANTER_SLOTS,
                        faces: [
                            outputs.clone(),                // down: outputs
                            vec![PLANTER_PLANT_SLOT],       // up: plant/seed
                            vec![PLANTER_FERTILIZER_SLOT],  // north: fertilizer
                            vec![PLANTER_FERTILIZER_SLOT],  // south: fertilizer
                            vec![PLANTER_FERTILIZER_SLOT],  // west: fertilizer
                            vec![PLANTER_FERTILIZER_SLOT],  // east: fertilizer
                        ],
                        inputs,
                        outputs,
                        menu: Some(full_id.clone()),
                    }
                }
                BlockKind::RaisedBed => ModContainer {
                    slots: RAISED_BED_SLOTS,
                    faces: std::array::from_fn(|_| vec![0, 1]),
                    inputs: vec![0, 1],
                    outputs: vec![],
                    menu: Some(full_id.clone()),
                },
                BlockKind::Crate => {
                    let all: Vec<usize> = (0..CRATE_SLOTS).collect();
                    ModContainer {
                        slots: CRATE_SLOTS,
                        faces: std::array::from_fn(|_| all.clone()),
                        inputs: all.clone(),
                        outputs: all,
                        menu: Some(full_id.clone()),
                    }
                }
            };
            registrar.block_container(&block_key, container);
            registrar.menu_part(&full_id, AgritechMenu);
        }

        crafting::register(registrar);
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if !matches!(
            event.phase,
            ServerTickPhase::ServerTickEnd {
                world_running: true
            }
        ) {
            return;
        }
        ensure_loaded(host);
        let should_flush = with_rt(|rt| {
            rt.tick_count = rt.tick_count.wrapping_add(1);
            rt.dirty && rt.tick_count % 200 == 0
        });
        if should_flush {
            flush_state(host);
        }
    }

    fn server_stopping(&self, host: &mut dyn ServerHost, _: &mut ServerStoppingEvent) {
        flush_state(host);
    }

    fn world_lifecycle(&self, host: &mut dyn ServerHost, event: &mut WorldLifecycleEvent<'_>) {
        if matches!(
            event.phase,
            WorldPhase::WorldCloseFinal | WorldPhase::WorldCloseFailed
        ) {
            flush_state(host);
            world_display::clear_runtime_state();
            let mut guard = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
            *guard = None;
        }
    }

    fn player_destroyed_block(
        &self,
        host: &mut dyn ServerHost,
        event: &mut PlayerDestroyedBlockEvent,
    ) {
        if let Some(level) = host.levels().list_levels().into_iter().next() {
            world_display::remove_displays_at(host, level, event.pos);
        }
        let removed_planter = with_rt(|rt| {
            let p = rt.state.planters.remove(&event.pos);
            let c = rt.state.crates.remove(&event.pos);
            let r = rt.state.raised_beds.remove(&event.pos);
            if p.is_some() || c.is_some() || r.is_some() {
                rt.dirty = true;
            }
            p
        });
        if let Some(meta) = removed_planter {
            if meta.cloche_installed {
                if let Some(player) = host.players().acting_player() {
                    if let Some(stack) = make_stack(host, "agritechtwo:cloche_dome", 1) {
                        let _ = player.give_stack(host, stack);
                    }
                }
            }
        }
    }

    fn use_item_on_block(
        &self,
        side: HostSide<'_>,
        event: &mut UseItemOnBlockEvent<'_>,
    ) -> Flow {
        let HostSide::Server(host) = side else {
            return Flow::Continue;
        };
        let pos = event.click.pos;
        let player_id = event.click.player;
        let Some(level) = host.levels().list_levels().into_iter().next() else {
            return Flow::Continue;
        };
        let Some(block_key) = level.block(host, pos) else {
            return Flow::Continue;
        };
        let block_id = block_key.id(host);
        let Some(kind) = block_kind(&block_id) else {
            return Flow::Continue;
        };
        let Some(player) = host.player(player_id) else {
            return Flow::Continue;
        };
        let Some(sel) = player.selected_slot(host) else {
            return Flow::Continue;
        };
        let held_opt = player
            .inventory_slots(host)
            .and_then(|inv| inv.into_iter().find(|(s, _)| *s == sel as u32).map(|(_, st)| st));

        let Some(held) = held_opt else {
            // Empty-hand shift-right-click interactions
            if bed_crate_ops::is_player_sneaking(host, player_id) {
                match kind {
                    BlockKind::Planter => {
                        let removed = with_rt(|rt| {
                            let Some(meta) = rt.state.planters.get_mut(&pos) else {
                                return false;
                            };
                            if planter_ops::remove_cloche(host, player_id, pos, meta) {
                                rt.dirty = true;
                                true
                            } else {
                                false
                            }
                        });
                        if removed {
                            return Flow::Cancel;
                        }
                    }
                    BlockKind::Crate => {
                        with_rt(|rt| {
                            bed_crate_ops::toggle_crate_vacuum(host, player_id, pos, &mut rt.state);
                            rt.dirty = true;
                        });
                        return Flow::Cancel;
                    }
                    BlockKind::RaisedBed => {}
                }
            }
            return Flow::Continue;
        };
        let held_id = held.item().id(host);

        match kind {
            BlockKind::Planter => {
                // Attach Cloche Dome
                if held_id == "agritechtwo:cloche_dome" {
                    let installed_now = with_rt(|rt| {
                        let m = rt.state.planters.entry(pos).or_default();
                        if m.cloche_installed {
                            false
                        } else {
                            m.cloche_installed = true;
                            rt.dirty = true;
                            true
                        }
                    });
                    if installed_now {
                        if player.has_infinite_materials(host) != Some(true) {
                            let _ = player.set_inventory_slot(host, sel as u32, held.shrink(1));
                        }
                        let _ = player.tell(
                            host,
                            Text::literal("Cloche Dome attached! (+15% speed, +10% yield)"),
                        );
                        return Flow::Cancel;
                    }
                }
                // Apply Hoe to till soil inside slot 1
                if is_hoe(host, &held) {
                    if planter_ops::try_till_soil_slot(
                        host,
                        player_id,
                        level,
                        pos,
                        sel as u32,
                        &held,
                    ) {
                        return Flow::Cancel;
                    }
                    let _ = player.tell(
                        host,
                        Text::literal("Place dirt in the Planter soil slot to till into farmland."),
                    );
                }
            }
            BlockKind::RaisedBed => {
                // Manual fertilizer boost on Raised Bed
                if let Some(fert) = fertilizer_data(&held_id) {
                    let boost = (fert.speed_multiplier * 200.0).round() as i32;
                    with_rt(|rt| {
                        let ticks = rt.state.raised_beds.entry(pos).or_insert(0);
                        *ticks = (*ticks).saturating_add(boost);
                        rt.dirty = true;
                    });
                    if player.has_infinite_materials(host) != Some(true) {
                        let _ = player.set_inventory_slot(host, sel as u32, held.shrink(1));
                    }
                    let _ = player.tell(
                        host,
                        Text::literal(format!("Applied fertilizer! (+{boost} growth ticks)")),
                    );
                    return Flow::Cancel;
                }
            }
            BlockKind::Crate => {
                if bed_crate_ops::is_player_sneaking(host, player_id) {
                    with_rt(|rt| {
                        bed_crate_ops::toggle_crate_vacuum(host, player_id, pos, &mut rt.state);
                        rt.dirty = true;
                    });
                    return Flow::Cancel;
                }
            }
        }
        Flow::Continue
    }

    fn register_commands(
        &self,
        _: &mut dyn ServerHost,
        event: &mut RegisterCommandsEvent<'_>,
    ) {
        event.commands.push(Command::new("agritech info"));
        event.commands.push(Command::new("agritech recipes"));
        event.commands.push(Command::new("agritech toggle <pos:block_pos>"));
    }

    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        let path = event.command.literals.as_slice();
        if path.first().map(String::as_str) != Some("agritech") {
            return Flow::Continue;
        }
        match path.get(1).map(String::as_str) {
            Some("recipes") => {
                let crops = PLANTER_RECIPES.iter().filter(|r| !r.is_tree).count();
                let trees = PLANTER_RECIPES.iter().filter(|r| r.is_tree).count();
                let _ = host.commands().feedback(Text::literal(format!(
                    "Agritech {MOD_VERSION}: {crops} crop recipes, {trees} tree recipes, {} soil modifiers, {} fertilizers, {} soil tags.",
                    SOIL_MODIFIERS.len(),
                    FERTILIZERS.len(),
                    SOIL_TAGS.len(),
                )));
            }
            Some("toggle") => {
                if let Some(CommandArgumentValue::BlockPos(pos)) = event.command.argument("pos") {
                    let pos = *pos;
                    let now = with_rt(|rt| {
                        let cur = rt.state.crates.entry(pos).or_insert(true);
                        *cur = !*cur;
                        rt.dirty = true;
                        *cur
                    });
                    let state_str = if now { "ON" } else { "OFF" };
                    let _ = host.commands().feedback(Text::literal(format!(
                        "Crate vacuum at [{}, {}, {}]: {state_str}",
                        pos[0], pos[1], pos[2]
                    )));
                }
            }
            _ => {
                let (planters, beds, crates) = with_rt(|rt| {
                    (
                        rt.state.planters.len(),
                        rt.state.raised_beds.len(),
                        rt.state.crates.len(),
                    )
                });
                let _ = host.commands().feedback(Text::literal(format!(
                    "Agritech {MOD_VERSION} (Horizon WASM): {} blocks (30 Planters, 13 Raised Beds, 13 Crates) + Cloche Dome. Tracked: {planters} planters, {beds} beds, {crates} crates.",
                    BLOCKS.len(),
                )));
            }
        }
        Flow::Cancel
    }
}

#[mod_api::horizon_part]
impl BlockPart for PlanterBe {
    fn use_without_item(
        &self,
        _: &mut dyn ServerHost,
        _: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        None
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for PlanterBe {
    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        let mut slots = Vec::with_capacity(PLANTER_SLOTS);
        slots.push(Some([8.0, 18.0])); // 0: plant
        slots.push(Some([8.0, 54.0])); // 1: soil
        slots.push(Some([152.0, 18.0])); // 2: fertilizer
        for row in 0..3 {
            for col in 0..4 {
                slots.push(Some([62.0 + col as f32 * 18.0, 18.0 + row as f32 * 18.0]));
            }
        }
        Some(Screen {
            width: 176.0,
            height: 166.0,
            slots,
            inventory_x: 8.0,
            inventory_y: 84.0,
            own_labels: false,
            own_background: false,
            ..Screen::default()
        })
    }

    fn screen_draw_v2(&self, _: &dyn ClientHost, event: &mut ScreenDrawV2Event<'_>) {
        let live = event.pos.and_then(|pos| with_rt(|rt| rt.live_ui.get(&pos).copied()));
        let (progress_pct, has_cloche, has_fertilizer) = if let Some(s) = live {
            (s.pct, s.has_cloche, s.has_fertilizer)
        } else {
            (
                event.data.first().copied().unwrap_or(0),
                event.data.get(2).copied().unwrap_or(0) != 0,
                event.data.get(3).copied().unwrap_or(0) != 0,
            )
        };
        gui_draw::draw_planter(
            event.draw,
            event.origin,
            progress_pct,
            has_cloche,
            has_fertilizer,
        );
    }

    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(
        &self,
        host: &mut dyn ServerHost,
        event: &mut BlockEntityTickEvent<'_>,
    ) {
        if event.entity.items.len() < PLANTER_SLOTS {
            *event.reply = BlockEntityTickReply::Unchanged;
            return;
        }
        ensure_loaded(host);

        let level_opt = host.levels().list_levels().into_iter().next();
        let exported = level_opt.is_some_and(|level| {
            planter_ops::try_export_down(
                host,
                level,
                event.pos,
                &mut event.entity.items,
                PLANTER_OUTPUT_START,
            )
        });

        let fert_item = event.entity.items[PLANTER_FERTILIZER_SLOT]
            .as_ref()
            .map(|s| s.item().id(host));
        let fert_opt = fert_item.as_deref().and_then(fertilizer_data);
        let cloche_installed_now = with_rt(|rt| {
            rt.state
                .planters
                .get(&event.pos)
                .is_some_and(|m| m.cloche_installed)
        });
        if event.entity.data.len() < 4 {
            event.entity.data.resize(4, 0);
        }
        let meta_changed = event.entity.data[2] != i32::from(cloche_installed_now)
            || event.entity.data[3] != i32::from(fert_opt.is_some());
        event.entity.data[2] = i32::from(cloche_installed_now);
        event.entity.data[3] = i32::from(fert_opt.is_some());

        let seed_id = event.entity.items[PLANTER_PLANT_SLOT]
            .as_ref()
            .map(|s| s.item().id(host));
        let soil_id = event.entity.items[PLANTER_SOIL_SLOT]
            .as_ref()
            .map(|s| s.item().id(host));

        let (Some(seed_id_str), Some(soil_id_str)) = (seed_id.as_deref(), soil_id.as_deref()) else {
            with_rt(|rt| {
                if let Some(m) = rt.state.planters.get_mut(&event.pos) {
                    if m.growth_ticks != 0 {
                        m.growth_ticks = 0;
                        rt.dirty = true;
                    }
                }
            });
            event.entity.data[0] = 0;
            event.entity.data[1] = 0;
            with_rt(|rt| {
                rt.live_ui.insert(
                    event.pos,
                    LiveUiSnapshot {
                        pct: 0,
                        has_cloche: cloche_installed_now,
                        has_fertilizer: fert_opt.is_some(),
                        ..LiveUiSnapshot::default()
                    },
                );
            });
            if let Some(level) = level_opt {
                world_display::sync_planter_display(
                    host,
                    level,
                    event.pos,
                    soil_id.as_deref(),
                    seed_id.as_deref(),
                    0,
                    cloche_installed_now,
                );
            }
            *event.reply = if exported || meta_changed {
                BlockEntityTickReply::Changed
            } else {
                BlockEntityTickReply::Unchanged
            };
            return;
        };

        let Some(recipe) = find_recipe(seed_id_str) else {
            if let Some(level) = level_opt {
                world_display::sync_planter_display(
                    host,
                    level,
                    event.pos,
                    soil_id.as_deref(),
                    seed_id.as_deref(),
                    0,
                    cloche_installed_now,
                );
            }
            *event.reply = if exported || meta_changed {
                BlockEntityTickReply::Changed
            } else {
                BlockEntityTickReply::Unchanged
            };
            return;
        };
        if !is_valid_seed_soil(seed_id_str, soil_id_str) {
            event.entity.data[0] = -1;
            event.entity.data[1] = 0;
            with_rt(|rt| {
                rt.live_ui.insert(
                    event.pos,
                    LiveUiSnapshot {
                        pct: -1,
                        has_cloche: cloche_installed_now,
                        has_fertilizer: fert_opt.is_some(),
                        ..LiveUiSnapshot::default()
                    },
                );
            });
            if let Some(level) = level_opt {
                world_display::sync_planter_display(
                    host,
                    level,
                    event.pos,
                    soil_id.as_deref(),
                    seed_id.as_deref(),
                    0,
                    cloche_installed_now,
                );
            }
            *event.reply = BlockEntityTickReply::Changed;
            return;
        }

        let soil_mod = soil_modifier(soil_id_str).unwrap_or(0.5);
        let fert_speed = fert_opt.map_or(1.0, |f| f.speed_multiplier);
        let fert_yield = fert_opt.map_or(1.0, |f| f.yield_multiplier);

        let (cloche_installed, next_ticks, rng_seed) = with_rt(|rt| {
            let m = rt.state.planters.entry(event.pos).or_default();
            m.growth_ticks = m.growth_ticks.saturating_add(1);
            rt.dirty = true;
            rt.rng_seed = rt.rng_seed.wrapping_add(0x9E37_79B9);
            (m.cloche_installed, m.growth_ticks, rt.rng_seed)
        });

        let cloche_speed = if cloche_installed {
            CLOCHE_SPEED_MULTIPLIER
        } else {
            1.0
        };
        let cloche_yield = if cloche_installed {
            CLOCHE_YIELD_MULTIPLIER
        } else {
            1.0
        };

        let needed = effective_processing_time(soil_mod, fert_speed, cloche_speed, 1.0);
        let pct = ((next_ticks as f32 / needed as f32) * 100.0).clamp(0.0, 100.0) as i32;
        event.entity.data[0] = pct;
        event.entity.data[1] = growth_stage(pct);
        event.entity.data[2] = i32::from(cloche_installed);
        event.entity.data[3] = i32::from(fert_opt.is_some());
        with_rt(|rt| {
            rt.live_ui.insert(
                event.pos,
                LiveUiSnapshot {
                    pct,
                    has_cloche: cloche_installed,
                    has_fertilizer: fert_opt.is_some(),
                    ..LiveUiSnapshot::default()
                },
            );
        });

        if let Some(level) = level_opt {
            world_display::sync_planter_display(
                host,
                level,
                event.pos,
                soil_id.as_deref(),
                seed_id.as_deref(),
                pct,
                cloche_installed,
            );
        }

        if next_ticks < needed {
            *event.reply = BlockEntityTickReply::Changed;
            return;
        }

        // Ready to harvest!
        let mut rng = MiniRng(rng_seed);
        let drops = roll_drops(recipe, fert_yield * cloche_yield, &mut rng);
        let mut any_inserted = false;
        for (drop_id, count) in drops {
            if insert_into_slots(host, &mut event.entity.items, PLANTER_OUTPUT_START, drop_id, count)
                > 0
            {
                any_inserted = true;
            }
        }

        if any_inserted {
            // Consume 1 fertilizer if active
            if fert_opt.is_some() {
                if let Some(fstack) = event.entity.items[PLANTER_FERTILIZER_SLOT].take() {
                    event.entity.items[PLANTER_FERTILIZER_SLOT] = fstack.shrink(1);
                }
            }
            with_rt(|rt| {
                if let Some(m) = rt.state.planters.get_mut(&event.pos) {
                    m.growth_ticks = 0;
                    rt.dirty = true;
                }
            });
            event.entity.data[0] = 0;
            event.entity.data[1] = 0;
            event.entity.data[3] = i32::from(event.entity.items[PLANTER_FERTILIZER_SLOT].is_some());
            *event.reply = BlockEntityTickReply::Changed;
        } else {
            *event.reply = if exported || meta_changed {
                BlockEntityTickReply::Changed
            } else {
                BlockEntityTickReply::Unchanged
            };
        }
    }
}

#[mod_api::horizon_part]
impl BlockPart for RaisedBedBe {}

#[mod_api::horizon_part]
impl BlockEntityPart for RaisedBedBe {
    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            width: 176.0,
            height: 166.0,
            slots: vec![
                Some([80.0, 20.0]), // 0: plant
                Some([80.0, 48.0]), // 1: soil
            ],
            inventory_x: 8.0,
            inventory_y: 84.0,
            own_labels: false,
            own_background: false,
            ..Screen::default()
        })
    }

    fn screen_draw_v2(&self, _: &dyn ClientHost, event: &mut ScreenDrawV2Event<'_>) {
        let live = event.pos.and_then(|pos| with_rt(|rt| rt.live_ui.get(&pos).copied()));
        let (progress_pct, sky_boost) = if let Some(s) = live {
            (s.pct, s.sky_boost)
        } else {
            (
                event.data.first().copied().unwrap_or(0),
                event.data.get(2).copied().unwrap_or(0) != 0,
            )
        };
        gui_draw::draw_raised_bed(event.draw, event.origin, progress_pct, sky_boost);
    }

    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(
        &self,
        host: &mut dyn ServerHost,
        event: &mut BlockEntityTickEvent<'_>,
    ) {
        if event.entity.items.len() < RAISED_BED_SLOTS {
            *event.reply = BlockEntityTickReply::Unchanged;
            return;
        }
        ensure_loaded(host);

        let level_opt = host.levels().list_levels().into_iter().next();
        let seed_id = event.entity.items[0].as_ref().map(|s| s.item().id(host));
        let soil_id = event.entity.items[1].as_ref().map(|s| s.item().id(host));
        let (Some(seed_id_str), Some(soil_id_str)) = (seed_id.as_deref(), soil_id.as_deref()) else {
            if let Some(level) = level_opt {
                world_display::sync_raised_bed_display(
                    host,
                    level,
                    event.pos,
                    soil_id.as_deref(),
                    seed_id.as_deref(),
                    0,
                );
            }
            *event.reply = BlockEntityTickReply::Unchanged;
            return;
        };
        let Some(recipe) = find_recipe(seed_id_str) else {
            if let Some(level) = level_opt {
                world_display::sync_raised_bed_display(
                    host,
                    level,
                    event.pos,
                    soil_id.as_deref(),
                    seed_id.as_deref(),
                    0,
                );
            }
            *event.reply = BlockEntityTickReply::Unchanged;
            return;
        };
        if !is_valid_seed_soil(seed_id_str, soil_id_str) {
            if let Some(level) = level_opt {
                world_display::sync_raised_bed_display(
                    host,
                    level,
                    event.pos,
                    soil_id.as_deref(),
                    seed_id.as_deref(),
                    0,
                );
            }
            *event.reply = BlockEntityTickReply::Unchanged;
            return;
        }

        let soil_mod = soil_modifier(soil_id_str).unwrap_or(0.5);
        let sky_mult = level_opt.map_or(1.0, |lvl| {
            bed_crate_ops::raised_bed_sky_day_multiplier(host, lvl, event.pos)
        });
        let needed = effective_processing_time(soil_mod, 1.0, 1.0, sky_mult);

        let (next_ticks, rng_seed) = with_rt(|rt| {
            let ticks = rt.state.raised_beds.entry(event.pos).or_insert(0);
            *ticks = ticks.saturating_add(1);
            rt.dirty = true;
            rt.rng_seed = rt.rng_seed.wrapping_add(0x517C_C1B7);
            (*ticks, rt.rng_seed)
        });

        if event.entity.data.len() < 3 {
            event.entity.data.resize(3, 0);
        }
        let pct = ((next_ticks as f32 / needed as f32) * 100.0).clamp(0.0, 100.0) as i32;
        event.entity.data[0] = pct;
        event.entity.data[1] = growth_stage(pct);
        event.entity.data[2] = i32::from(sky_mult > 1.0);
        with_rt(|rt| {
            rt.live_ui.insert(
                event.pos,
                LiveUiSnapshot {
                    pct,
                    sky_boost: sky_mult > 1.0,
                    ..LiveUiSnapshot::default()
                },
            );
        });

        if let Some(level) = level_opt {
            world_display::sync_raised_bed_display(
                host,
                level,
                event.pos,
                soil_id.as_deref(),
                seed_id.as_deref(),
                pct,
            );
        }

        if next_ticks >= needed {
            let mut rng = MiniRng(rng_seed);
            let drops = roll_drops(recipe, 1.0, &mut rng);
            if let Some(level) = host.levels().list_levels().into_iter().next() {
                let x = event.pos[0] as f64 + 0.5;
                let y = event.pos[1] as f64 + 0.5;
                let z = event.pos[2] as f64 + 0.5;
                for (drop_id, count) in drops {
                    if let Some(stack) = make_stack(host, drop_id, count) {
                        let _ = level.spawn_item(host, x, y, z, stack, 10);
                    }
                }
            }
            with_rt(|rt| {
                rt.state.raised_beds.insert(event.pos, 0);
                rt.dirty = true;
            });
            event.entity.data[0] = 0;
            event.entity.data[1] = 0;
        }
        *event.reply = BlockEntityTickReply::Changed;
    }
}

#[mod_api::horizon_part]
impl BlockPart for CrateBe {}

#[mod_api::horizon_part]
impl BlockEntityPart for CrateBe {
    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        let mut slots = Vec::with_capacity(CRATE_SLOTS);
        for row in 0..6 {
            for col in 0..9 {
                slots.push(Some([8.0 + col as f32 * 18.0, 18.0 + row as f32 * 18.0]));
            }
        }
        Some(Screen {
            width: 176.0,
            height: 222.0,
            slots,
            inventory_x: 8.0,
            inventory_y: 140.0,
            own_labels: false,
            own_background: false,
            ..Screen::default()
        })
    }

    fn screen_draw_v2(&self, _: &dyn ClientHost, event: &mut ScreenDrawV2Event<'_>) {
        let live = event.pos.and_then(|pos| with_rt(|rt| rt.live_ui.get(&pos).copied()));
        let collecting = live
            .map(|s| s.collecting)
            .unwrap_or_else(|| event.data.get(1).copied().unwrap_or(1) != 0);
        gui_draw::draw_crate(event.draw, event.origin, collecting);
    }

    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(
        &self,
        host: &mut dyn ServerHost,
        event: &mut BlockEntityTickEvent<'_>,
    ) {
        if event.entity.items.len() < CRATE_SLOTS {
            *event.reply = BlockEntityTickReply::Unchanged;
            return;
        }
        ensure_loaded(host);

        let collecting = with_rt(|rt| *rt.state.crates.get(&event.pos).unwrap_or(&true));
        if event.entity.data.len() < 2 {
            event.entity.data.resize(2, 0);
        }
        let mode_changed = event.entity.data[1] != i32::from(collecting);
        event.entity.data[1] = i32::from(collecting);
        if !collecting {
            *event.reply = if mode_changed {
                BlockEntityTickReply::Changed
            } else {
                BlockEntityTickReply::Unchanged
            };
            return;
        }

        event.entity.data[0] = event.entity.data[0].saturating_add(1);
        if (event.entity.data[0] as u32) < CRATE_PICKUP_INTERVAL_TICKS {
            *event.reply = BlockEntityTickReply::Changed;
            return;
        }
        event.entity.data[0] = 0;

        let Some(level) = host.levels().list_levels().into_iter().next() else {
            *event.reply = BlockEntityTickReply::Changed;
            return;
        };

        let r = CRATE_PICKUP_RADIUS as f64;
        let min = [
            event.pos[0] as f64 - r,
            event.pos[1] as f64 - r,
            event.pos[2] as f64 - r,
        ];
        let max = [
            event.pos[0] as f64 + 1.0 + r,
            event.pos[1] as f64 + 1.0 + r,
            event.pos[2] as f64 + 1.0 + r,
        ];

        if let Some(items) = level.item_entities(host) {
            for (ent, item_stack) in items {
                let Some([ex, ey, ez]) = ent.position(host) else {
                    continue;
                };
                if ex < min[0]
                    || ex > max[0]
                    || ey < min[1]
                    || ey > max[1]
                    || ez < min[2]
                    || ez > max[2]
                {
                    continue;
                }
                let item_id = item_stack.item().id(host);
                let count = item_stack.count();
                let inserted = insert_into_slots(host, &mut event.entity.items, 0, &item_id, count);
                if inserted > 0 {
                    let _ = ent.discard(host);
                    if inserted < count {
                        if let Some(rem) = item_stack.shrink(inserted) {
                            let _ = level.spawn_item(host, ex, ey, ez, rem, 10);
                        }
                    }
                }
            }
        }
        *event.reply = BlockEntityTickReply::Changed;
    }
}

#[mod_api::horizon_part]
impl MenuPart for AgritechMenu {
    fn menu_slot_rules(&self, host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container != MenuContainer::Main {
            return;
        }
        let menu_bare = event
            .menu
            .strip_prefix("agritechtwo:")
            .unwrap_or(&event.menu);
        let Some(kind) = block_kind(menu_bare) else {
            return;
        };
        let item_id = event.stack.item().id(host);
        match kind {
            BlockKind::Planter => match event.slot {
                PLANTER_PLANT_SLOT => {
                    if find_recipe(&item_id).is_none() {
                        event.may_place = false;
                    }
                }
                PLANTER_SOIL_SLOT => {
                    if !is_valid_soil_for_any_recipe(&item_id) {
                        event.may_place = false;
                    } else {
                        event.max_stack = event.max_stack.min(1);
                    }
                }
                PLANTER_FERTILIZER_SLOT => {
                    if fertilizer_data(&item_id).is_none() {
                        event.may_place = false;
                    }
                }
                _ => {
                    // Output slots (3..15) are extract-only
                    event.may_place = false;
                }
            },
            BlockKind::RaisedBed => match event.slot {
                0 => {
                    if find_recipe(&item_id).is_none() {
                        event.may_place = false;
                    }
                }
                1 => {
                    if !is_valid_soil_for_any_recipe(&item_id) {
                        event.may_place = false;
                    } else {
                        event.max_stack = event.max_stack.min(1);
                    }
                }
                _ => {
                    event.may_place = false;
                }
            },
            BlockKind::Crate => {}
        }
    }
}


