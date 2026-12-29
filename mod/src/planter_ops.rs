//! Planter-specific mechanics for Agritech (AT2):
//! - Removing an installed Cloche Dome (shift-right-click with empty hand)
//! - Tilling dirt-like soil in slot 1 into farmland with a held hoe
//! - Auto-exporting harvested outputs from slots `output_start..` into the container below

use agritech_core::{PLANTER_SOIL_SLOT, PlanterMeta, till_soil};
use mod_api::{
    Direction, HostTransaction, ITEMS, Identifier, ItemResource, ItemStack, LevelRef, ServerHost,
    Text,
};

fn make_item_stack(host: &dyn ServerHost, item_id: &str, count: u32) -> Option<ItemStack> {
    let ident = Identifier::parse(item_id).ok()?;
    let key = host.item_key(&ident)?;
    let mut stack = ItemStack::of(key);
    let _ = stack.set_count(count.max(1));
    Some(stack)
}

/// Removes an installed Cloche Dome when the player shift-right-clicks with an empty hand.
///
/// Clears `meta.cloche_installed`, returns `agritechtwo:cloche_dome` via `player.give_stack`,
/// notifies the player via `player.tell`, and returns `true` if a dome was removed.
pub fn remove_cloche(
    host: &mut dyn ServerHost,
    player_id: u128,
    _pos: [i32; 3],
    meta: &mut PlanterMeta,
) -> bool {
    if !meta.cloche_installed {
        return false;
    }
    let Some(player) = host.player(player_id) else {
        return false;
    };
    let entity = player.entity();
    let sneaking =
        entity.is_shift_key_down(host) == Some(true) || entity.is_crouching(host) == Some(true);
    if !sneaking {
        return false;
    }
    if let (Some(sel), Some(inv)) = (player.selected_slot(host), player.inventory_slots(host)) {
        if inv.iter().any(|(slot, _)| *slot == sel as u32) {
            return false;
        }
    }

    meta.cloche_installed = false;
    if let Some(dome) = make_item_stack(host, "agritechtwo:cloche_dome", 1) {
        let _ = player.give_stack(host, dome);
    }
    let _ = player.tell(host, Text::literal("Cloche Dome removed."));
    true
}

/// Attempts to till the soil stack in the planter's slot 1 (`PLANTER_SOIL_SLOT`) using a held hoe.
///
/// Replaces slot 1 inside `host.transaction` via `BlockEntityRef::set_item_slot`, damages the
/// held hoe by 1 (unless the player has infinite materials), notifies the player, and returns
/// `true` if the soil was tilled.
pub fn try_till_soil_slot(
    host: &mut dyn ServerHost,
    player_id: u128,
    level: LevelRef,
    pos: [i32; 3],
    held_slot: u32,
    held_stack: &ItemStack,
) -> bool {
    let Some(be) = host.block_entity(level, pos) else {
        return false;
    };
    let Ok(Some(soil_stack)) = be.item_slot(host, PLANTER_SOIL_SLOT as u32) else {
        return false;
    };
    let soil_id = soil_stack.item().id(host);
    let Some(tilled_id) = till_soil(&soil_id) else {
        return false;
    };
    let Some(tilled_stack) = make_item_stack(host, tilled_id, soil_stack.count()) else {
        return false;
    };

    let updated = host.transaction::<bool, ()>(|host, tx| {
        match be.set_item_slot(host, tx, PLANTER_SOIL_SLOT as u32, Some(tilled_stack)) {
            Ok(true) => Ok(true),
            _ => Err(()),
        }
    });
    if updated != Ok(true) {
        return false;
    }
    let _ = be.set_changed(host);

    if let Some(player) = host.player(player_id) {
        if player.has_infinite_materials(host) != Some(true) {
            let max_dmg = host.max_damage(held_stack.item()).unwrap_or(0);
            if max_dmg > 0 {
                let next_dmg = held_stack.damage().saturating_add(1);
                let next_stack = if next_dmg >= max_dmg {
                    None
                } else {
                    let mut damaged = held_stack.clone();
                    damaged.set_damage(next_dmg);
                    Some(damaged)
                };
                let _ = player.set_inventory_slot(host, held_slot, next_stack);
            }
        }
        let _ = player.tell(host, Text::literal("Tilled soil into farmland!"));
    }
    true
}

/// Pushes items from `items[output_start..]` into any `ITEMS`-capable container directly below
/// `pos` (`[pos[0], pos[1] - 1, pos[2]]`, entered from `Direction::Up`).
///
/// Runs inside `host.transaction` and returns `true` if at least one item moved.
pub fn try_export_down(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    items: &mut [Option<ItemStack>],
    output_start: usize,
) -> bool {
    if output_start >= items.len() || items[output_start..].iter().all(Option::is_none) {
        return false;
    }
    let below = [pos[0], pos[1].saturating_sub(1), pos[2]];
    let Some(target) = level.capability(host, &ITEMS, below, Some(Direction::Up)) else {
        return false;
    };

    let result = host.transaction::<bool, ()>(|host, tx| {
        let mut moved_any = false;
        for slot in &mut items[output_start..] {
            let Some(stack) = slot.take() else {
                continue;
            };
            let count = stack.count();
            let resource = ItemResource::of(&stack);
            let inserted = target.insert_any(host, tx, &resource, count);
            if inserted > 0 {
                moved_any = true;
                *slot = stack.shrink(inserted);
            } else {
                *slot = Some(stack);
            }
        }
        if moved_any { Ok(true) } else { Err(()) }
    });

    result == Ok(true)
}
