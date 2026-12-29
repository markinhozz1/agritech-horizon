//! Horizon `CraftingRecipeKind` serializer for `agritechtwo:durability_shapeless`.
//!
//! Backs the 4 farmland-tilling crafting recipes from Agritech 4.0.0.4:
//! - `dirt_to_farmland`: `minecraft:dirt` + `#minecraft:hoes` -> `minecraft:farmland`
//! - `grass_to_farmland`: `minecraft:grass_block` + `#minecraft:hoes` -> `minecraft:farmland`
//! - `coarse_dirt_to_farmland`: `minecraft:coarse_dirt` + `#minecraft:hoes` -> `minecraft:farmland`
//! - `rooted_dirt_to_farmland`: `minecraft:rooted_dirt` + `#minecraft:hoes` -> `minecraft:farmland`
//!
//! Horizon `api = "0.2"` constraint: `CraftingRecipeKind` callbacks do not receive
//! a `&dyn Host`, so item keys and max durability values for the 4 soil inputs,
//! `minecraft:farmland`, and the 6 vanilla hoes (wooden/stone/iron/golden/diamond/
//! netherite) are pre-resolved during `register()`. Modded or tag-only hoes outside
//! that set cannot be resolved without a host-aware recipe callback.

use mod_api::serde_json::{self, Value as JsonValue};
use mod_api::{CraftingGrid, CraftingRecipeCodec, CraftingRecipeKind, ItemKey, ItemStack, Registrar};

/// Pre-resolved vanilla hoe entry: registry id, `ItemKey`, and vanilla `max_damage`.
struct HoeEntry {
    id: &'static str,
    key: ItemKey,
    max_damage: u32,
}

/// Pre-resolved item entry for soil ingredients and recipe results.
struct ItemEntry {
    id: &'static str,
    key: ItemKey,
}

/// Wire-encoded recipe value decoded from an `agritechtwo:durability_shapeless` JSON file.
#[derive(Clone, Debug, PartialEq, Eq, mod_api::Wire)]
pub struct DurabilityShapelessValue {
    pub category: String,
    pub durability_per_item: u32,
    pub ingredients: Vec<String>,
    pub tool: String,
    pub result_id: String,
    pub result_count: u32,
}

/// `CraftingRecipeKind` implementation for `agritechtwo:durability_shapeless`.
pub struct DurabilityShapelessKind {
    hoes: Vec<HoeEntry>,
    items: Vec<ItemEntry>,
}

impl DurabilityShapelessKind {
    fn from_registrar(registrar: &mut dyn Registrar) -> Self {
        let hoe_defs: &[(&'static str, u32)] = &[
            ("minecraft:wooden_hoe", 59),
            ("minecraft:stone_hoe", 131),
            ("minecraft:iron_hoe", 250),
            ("minecraft:golden_hoe", 32),
            ("minecraft:diamond_hoe", 1561),
            ("minecraft:netherite_hoe", 2031),
        ];
        let item_ids: &[&'static str] = &[
            "minecraft:dirt",
            "minecraft:grass_block",
            "minecraft:coarse_dirt",
            "minecraft:rooted_dirt",
            "minecraft:farmland",
        ];

        let hoes = hoe_defs
            .iter()
            .map(|(id, max_damage)| HoeEntry {
                id,
                key: registrar.item_key(id),
                max_damage: *max_damage,
            })
            .collect();
        let items = item_ids
            .iter()
            .map(|id| ItemEntry {
                id,
                key: registrar.item_key(id),
            })
            .collect();

        Self { hoes, items }
    }

    fn resolve_item(&self, id: &str) -> Option<ItemKey> {
        self.items
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.key)
            .or_else(|| self.hoes.iter().find(|h| h.id == id).map(|h| h.key))
    }

    fn hoe_max_damage(&self, tool_spec: &str, key: ItemKey) -> Option<u32> {
        if tool_spec == "#minecraft:hoes" {
            self.hoes
                .iter()
                .find(|h| h.key == key)
                .map(|h| h.max_damage)
        } else {
            self.hoes
                .iter()
                .find(|h| h.id == tool_spec && h.key == key)
                .map(|h| h.max_damage)
        }
    }

    /// Match the grid against `value`, returning the index of the tool cell on success.
    fn match_tool_cell(&self, value: &DurabilityShapelessValue, grid: &CraftingGrid) -> Option<usize> {
        let occupied_count = grid.cells.iter().filter(|c| c.is_some()).count();
        if value.ingredients.is_empty() || occupied_count != value.ingredients.len() + 1 {
            return None;
        }

        let mut used = vec![false; grid.cells.len()];
        for ing_id in &value.ingredients {
            let ing_key = self.resolve_item(ing_id)?;
            let pos = grid.cells.iter().enumerate().position(|(idx, slot)| {
                !used[idx] && slot.as_ref().is_some_and(|st| st.item() == ing_key)
            })?;
            used[pos] = true;
        }

        let (tool_idx, tool_stack) = grid
            .cells
            .iter()
            .enumerate()
            .find(|(idx, slot)| !used[*idx] && slot.is_some())?;
        let tool_stack = tool_stack.as_ref()?;
        self.hoe_max_damage(&value.tool, tool_stack.item())?;
        Some(tool_idx)
    }
}

impl CraftingRecipeKind for DurabilityShapelessKind {
    type Value = DurabilityShapelessValue;

    fn codec(&self) -> Option<CraftingRecipeCodec<Self::Value>> {
        Some(CraftingRecipeCodec::wire())
    }

    fn decode(&self, json: &str) -> Result<Self::Value, String> {
        let root: JsonValue =
            serde_json::from_str(json).map_err(|e| format!("invalid recipe JSON: {e}"))?;
        let obj = root
            .as_object()
            .ok_or_else(|| "durability_shapeless recipe must be a JSON object".to_string())?;

        let category = obj
            .get("category")
            .and_then(JsonValue::as_str)
            .unwrap_or("misc")
            .to_string();

        let durability_per_item = match obj.get("durability_per_item") {
            None => 1u32,
            Some(v) => {
                let n = v
                    .as_u64()
                    .ok_or_else(|| "durability_per_item must be a positive integer".to_string())?;
                if n == 0 || n > u32::MAX as u64 {
                    return Err("durability_per_item out of range".to_string());
                }
                n as u32
            }
        };

        let raw_ingredients = obj
            .get("ingredients")
            .and_then(JsonValue::as_array)
            .ok_or_else(|| "ingredients must be an array".to_string())?;
        if raw_ingredients.is_empty() {
            return Err("ingredients must not be empty".to_string());
        }
        let mut ingredients = Vec::with_capacity(raw_ingredients.len());
        for entry in raw_ingredients {
            let id = entry
                .as_str()
                .ok_or_else(|| "each ingredient must be an item id string".to_string())?;
            if self.resolve_item(id).is_none() {
                return Err(format!("unsupported ingredient item: {id}"));
            }
            ingredients.push(id.to_string());
        }

        let tool = obj
            .get("tool")
            .and_then(JsonValue::as_str)
            .ok_or_else(|| "tool must be a string or tag".to_string())?
            .to_string();
        if tool != "#minecraft:hoes" && !self.hoes.iter().any(|h| h.id == tool) {
            return Err(format!("unsupported tool: {tool}"));
        }

        let result_obj = obj
            .get("result")
            .and_then(JsonValue::as_object)
            .ok_or_else(|| "result must be an object".to_string())?;
        let result_id = result_obj
            .get("id")
            .and_then(JsonValue::as_str)
            .ok_or_else(|| "result.id must be a string".to_string())?
            .to_string();
        if self.resolve_item(&result_id).is_none() {
            return Err(format!("unsupported result item: {result_id}"));
        }
        let result_count = match result_obj.get("count") {
            None => 1u32,
            Some(v) => {
                let n = v
                    .as_u64()
                    .ok_or_else(|| "result.count must be a positive integer".to_string())?;
                if !(1..=99).contains(&n) {
                    return Err("result.count must be between 1 and 99".to_string());
                }
                n as u32
            }
        };

        Ok(DurabilityShapelessValue {
            category,
            durability_per_item,
            ingredients,
            tool,
            result_id,
            result_count,
        })
    }

    fn write(&self, value: &Self::Value) -> Result<String, String> {
        let json = serde_json::json!({
            "category": value.category,
            "durability_per_item": value.durability_per_item,
            "ingredients": value.ingredients,
            "tool": value.tool,
            "result": {
                "id": value.result_id,
                "count": value.result_count,
            }
        });
        serde_json::to_string(&json).map_err(|e| format!("failed to write recipe JSON: {e}"))
    }

    fn matches(&self, value: &Self::Value, grid: CraftingGrid) -> bool {
        self.match_tool_cell(value, &grid).is_some()
    }

    fn assemble(&self, value: &Self::Value, _grid: CraftingGrid) -> Option<ItemStack> {
        let result_key = self.resolve_item(&value.result_id)?;
        ItemStack::new(result_key, value.result_count)
    }

    fn remaining_items(
        &self,
        value: &Self::Value,
        grid: CraftingGrid,
    ) -> Option<Vec<Option<ItemStack>>> {
        let tool_idx = self.match_tool_cell(value, &grid)?;
        let tool_stack = grid.cells[tool_idx].as_ref()?;
        let max_damage = self.hoe_max_damage(&value.tool, tool_stack.item())?;

        let mut out = vec![None; grid.cells.len()];
        let next_damage = tool_stack.damage().saturating_add(value.durability_per_item);
        if next_damage < max_damage {
            let mut damaged = tool_stack.clone();
            let _ = damaged.set_count(1);
            damaged.set_damage(next_damage);
            out[tool_idx] = Some(damaged);
        }
        Some(out)
    }
}

/// Register the `agritechtwo:durability_shapeless` crafting recipe serializer.
pub fn register(registrar: &mut dyn Registrar) {
    let kind = DurabilityShapelessKind::from_registrar(registrar);
    registrar.register_crafting_recipe_serializer("durability_shapeless", kind);
}
