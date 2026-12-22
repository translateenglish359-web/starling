//! The armor durability HUD: what is left of each piece worn, as a number beside its icon, in a
//! column right of the hotbar. Switched with `.armor`, moved with `.armor dx dy`.
use super::*;
use horizon_client::hud::{HudBatch, rgba};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};

static SHOWN: AtomicBool = AtomicBool::new(true);
static SHIFT_X: AtomicI32 = AtomicI32::new(0);
static SHIFT_Y: AtomicI32 = AtomicI32::new(0);

impl Game<'_> {
    /// `.armor` switches the column; `.armor dx dy` moves it by that many GUI units.
    pub(crate) fn armor_hud_command(&mut self, args: &str) {
        let numbers: Vec<i32> = args.split_whitespace().filter_map(|w| w.parse().ok()).collect();
        let text = if numbers.len() == 2 {
            SHIFT_X.store(numbers[0], Relaxed);
            SHIFT_Y.store(numbers[1], Relaxed);
            format!("Armor HUD digeser ke {} {}", numbers[0], numbers[1])
        } else {
            let on = !SHOWN.fetch_xor(true, Relaxed);
            format!("Armor HUD: {}", if on { "ON" } else { "OFF" })
        };
        self.system_message(crate::text::Text::literal(text));
    }

    /// Head to feet, top to bottom: the left durability in white, the piece's icon to its right.
    pub(crate) fn draw_armor_hud(&self, batch: &mut HudBatch) {
        if !SHOWN.load(Relaxed) || self.screen != Screen::Playing {
            return;
        }
        let atlas = &self.gui.atlas;
        let items = self.items();
        let icon_x = (batch.width / 2.0 + 99.0 + SHIFT_X.load(Relaxed) as f32).round();
        // The top of the lowest icon: level with the hunger bar.
        let bottom = batch.height - 43.0 + SHIFT_Y.load(Relaxed) as f32;
        let white = rgba(255, 255, 255, 255);
        for (row, slot) in self.armor.iter().enumerate() {
            let Some(stack) = slot else {
                continue;
            };
            if !horizon_client::stations::is_damageable(items, stack) {
                continue;
            }
            let info = items.get(&stack.item);
            let max = i64::from(stack.max_damage(info));
            let left = (max - i64::from(stack.effective_damage(info))).max(0);
            let y = (bottom - (3 - row) as f32 * 15.0).round();
            let text = left.to_string();
            let width = HudBatch::text_width(atlas, &text);
            batch.text(atlas, &text, icon_x - 3.0 - width, y + 4.0, white, true);
            self.draw_item(batch, stack, icon_x, y);
        }
    }
}
