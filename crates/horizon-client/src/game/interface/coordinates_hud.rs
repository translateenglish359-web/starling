//! The coordinates line above the hotbar: `XYZ x y z | DAY n [hh:mm]`, switched with `.xyz`.
use super::*;
use horizon_client::hud::{HudBatch, rgba};

impl Game<'_> {
    /// LiteMiner's count under the crosshair: how many blocks the one you look at takes along.
    pub(crate) fn draw_liteminer_count(&self, batch: &mut HudBatch) {
        let n = crate::game::LITEMINER_PREVIEW.load(std::sync::atomic::Ordering::Relaxed);
        if n < 2 || self.screen != Screen::Playing {
            return;
        }
        let text = format!("{n} Blocks");
        let atlas = &self.gui.atlas;
        let at = ((batch.width / 2.0) + 12.0).round();
        let top = ((batch.height / 2.0) + 6.0).round();
        batch.text(atlas, &text, at, top, rgba(85, 255, 255, 255), true);
        let mode = crate::game::LITEMINER_MODE.load(std::sync::atomic::Ordering::Relaxed) as usize;
        let name = crate::game::LITEMINER_MODES[mode.min(3)];
        batch.text(atlas, name, at, top + 10.0, rgba(255, 255, 255, 255), true);
    }

    /// Gold labels and white numbers, centred above the status bars (hidden with F1 like the
    /// rest of the HUD, by the caller).
    pub(crate) fn draw_coordinates(&self, batch: &mut HudBatch) {
        if !crate::game::COORDS_HUD.load(std::sync::atomic::Ordering::Relaxed)
            || self.screen != Screen::Playing
        {
            return;
        }
        let Some(p) = self.player.as_ref() else {
            return;
        };
        let (x, y, z) = (
            p.position.x.floor() as i64,
            p.position.y.floor() as i64,
            p.position.z.floor() as i64,
        );
        let time = self.view_day_time();
        let day = time.div_euclid(24000);
        // Tick 0 of a day is 06:00.
        let tick = time.rem_euclid(24000);
        let (hour, minute) = (((tick / 1000) + 6) % 24, (tick % 1000) * 60 / 1000);
        let (gold, white) = (rgba(255, 170, 0, 255), rgba(255, 255, 255, 255));
        let parts = [
            ("XYZ".to_string(), gold),
            (" ".to_string(), white),
            (format!("{x} {y} {z}"), white),
            (" ".to_string(), white),
            ("|".to_string(), gold),
            (" ".to_string(), white),
            (format!("DAY {day}"), white),
            (" ".to_string(), white),
            ("[".to_string(), gold),
            (format!("{hour:02}:{minute:02}"), white),
            ("]".to_string(), gold),
        ];
        let atlas = &self.gui.atlas;
        let total: f32 = parts
            .iter()
            .map(|(text, _)| HudBatch::text_width(atlas, text))
            .sum();
        let mut at = ((batch.width - total) / 2.0).round();
        let top = (batch.height - 61.0).round();
        for (text, colour) in &parts {
            batch.text(atlas, text, at, top, *colour, true);
            at += HudBatch::text_width(atlas, text);
        }
    }
}
