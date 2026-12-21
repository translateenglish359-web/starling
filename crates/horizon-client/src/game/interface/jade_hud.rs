//! Jade for what is under the crosshair: a block (its icon, name, where it comes from, how hard
//! it is and how grown a crop is) or a mob (its name and health). A box at the top of the
//! screen, switched with `.jade`.
use super::*;
use horizon_client::hud::{HudBatch, rgba};

/// A crop's `age` at which it is fully grown.
const CROPS: [(&str, u32); 10] = [
    ("minecraft:wheat", 7),
    ("minecraft:potatoes", 7),
    ("minecraft:carrots", 7),
    ("minecraft:beetroots", 3),
    ("minecraft:nether_wart", 3),
    ("minecraft:sweet_berry_bush", 3),
    ("minecraft:cocoa", 2),
    ("minecraft:melon_stem", 7),
    ("minecraft:pumpkin_stem", 7),
    ("minecraft:pitcher_crop", 4),
];

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// "minecraft:oak_planks" as ("Minecraft", "Oak Planks", "minecraft", "oak_planks").
fn split_name(id: &str) -> (String, String, String, String) {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let pretty = path.split('_').map(capitalised).collect::<Vec<_>>().join(" ");
    (capitalised(namespace), pretty, namespace.to_string(), path.to_string())
}

impl Game<'_> {
    pub(crate) fn draw_jade(&self, batch: &mut HudBatch) {
        if !crate::game::JADE_HUD.load(std::sync::atomic::Ordering::Relaxed)
            || self.screen != Screen::Playing
        {
            return;
        }
        let (white, blue, grey, green, red) = (
            rgba(255, 255, 255, 255),
            rgba(85, 153, 255, 255),
            rgba(170, 170, 170, 255),
            rgba(110, 230, 110, 255),
            rgba(255, 85, 85, 255),
        );
        let mut lines: Vec<(String, u32)> = Vec::new();
        let mut icon: Option<ItemStack> = None;
        // Health as (now, most), drawn as a bar under the text.
        let mut health: Option<(f32, f32)> = None;
        if self.entity_targeted() {
            // A mob under the crosshair: its name and health.
            let Some((index, _, _)) = self.mob_hit() else {
                return;
            };
            let Some(mob) = self.mobs.get(index) else {
                return;
            };
            let (mod_name, pretty, namespace, path) = split_name(&mob.kind.id);
            let title = match &mob.custom_name {
                Some(name) => name.clone(),
                None => crate::lang::get_or(&format!("entity.{namespace}.{path}"), &pretty),
            };
            lines.push((title, white));
            lines.push((mod_name, blue));
            health = Some((mob.health.max(0.0), mob.kind.max_health));
            lines.push((
                format!("Nyawa {:.0} / {:.0}", mob.health.max(0.0), mob.kind.max_health),
                red,
            ));
        } else {
            let Some(hit) = self.pick() else {
                return;
            };
            let [x, y, z] = hit.pos;
            let state = self.world.block(x, y, z);
            let facts = self.res.facts();
            if facts.is_air(state) {
                return;
            }
            let id: &str = &facts.get(state).name;
            let (mod_name, pretty, namespace, path) = split_name(id);
            lines.push((
                crate::lang::get_or(&format!("block.{namespace}.{path}"), &pretty),
                white,
            ));
            lines.push((mod_name, blue));
            let hardness = facts.get(state).hardness;
            lines.push((
                if hardness < 0.0 {
                    "Tidak bisa dipecahkan".to_string()
                } else {
                    format!("Kekerasan {hardness:.1}")
                },
                grey,
            ));
            let max = CROPS.iter().find(|(name, _)| *name == id).map(|c| c.1);
            if let Some(max) = max
                && let Some(age) = self
                    .pack
                    .assets
                    .registry
                    .state(state)
                    .and_then(|s| s.properties.get("age"))
                    .and_then(|a| a.parse::<u32>().ok())
            {
                lines.push((
                    format!("Pertumbuhan {age}/{max} ({}%)", age * 100 / max.max(1)),
                    green,
                ));
            }
            icon = self.clone_stack(hit.pos, false);
        }
        let atlas = &self.gui.atlas;
        let widest = lines
            .iter()
            .map(|(text, _)| HudBatch::text_width(atlas, text))
            .fold(0.0_f32, f32::max);
        // The icon takes a 16 by 16 column on the left; the health bar a row at the bottom.
        let text_left = if icon.is_some() { 28.0 } else { 6.0 };
        let bar = if health.is_some() { 8.0 } else { 0.0 };
        let w = (widest + text_left + 6.0).max(if health.is_some() { 80.0 } else { 0.0 });
        let h = (lines.len() as f32 * 10.0 + 6.0 + bar).max(if icon.is_some() { 26.0 } else { 0.0 });
        let (left, top) = (((batch.width - w) / 2.0).round(), 36.0);
        batch.fill(atlas, left, top, w, h, rgba(16, 16, 16, 190));
        let edge = rgba(90, 90, 90, 230);
        batch.fill(atlas, left, top, w, 1.0, edge);
        batch.fill(atlas, left, top + h - 1.0, w, 1.0, edge);
        batch.fill(atlas, left, top, 1.0, h, edge);
        batch.fill(atlas, left + w - 1.0, top, 1.0, h, edge);
        for (i, (text, colour)) in lines.iter().enumerate() {
            batch.text(
                atlas,
                text,
                left + text_left,
                top + 4.0 + i as f32 * 10.0,
                *colour,
                true,
            );
        }
        if let Some((now, most)) = health {
            let (bar_left, bar_top, bar_width) = (left + 6.0, top + h - 11.0, w - 12.0);
            batch.fill(atlas, bar_left, bar_top, bar_width, 5.0, rgba(60, 20, 20, 255));
            let fraction = if most > 0.0 { (now / most).clamp(0.0, 1.0) } else { 0.0 };
            batch.fill(atlas, bar_left, bar_top, bar_width * fraction, 5.0, rgba(220, 40, 40, 255));
        }
        if let Some(stack) = icon {
            self.draw_item(batch, &stack, left + 6.0, top + 5.0);
        }
    }
}
