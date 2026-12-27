//! A profile panel on the HUD (name, rank, balance of the `money` scoreboard) and Clear Drop:
//! every 5 minutes the dropped items are removed so a world with many drops does not lag. A
//! countdown is on the panel and the chat warns at 30 and 10 seconds.
//!
//! `.rank TEXT` sets the rank, `.profil` shows or hides the panel, `.cleardrop` turns Clear Drop
//! on or off and `.cleardrop now` clears at once. Kept in `starling-profil.txt` in the game folder.
use super::*;
use horizon_client::hud::HudBatch;
use horizon_client::hud_layout::{self, GuiDraw};
use std::sync::Mutex;

const FILE: &str = "starling-profil.txt";
/// 5 minutes of game ticks.
const CLEAR_TICKS: u32 = 6000;

struct Profile {
    rank: String,
    panel: bool,
    clear: bool,
    /// Ticks until the next Clear Drop.
    ticks: u32,
    /// Ticks since the panel's numbers were last read.
    since: u32,
    name: String,
    balance: Option<i64>,
    loaded: bool,
}

static PROFILE: Mutex<Profile> = Mutex::new(Profile {
    rank: String::new(),
    panel: true,
    clear: true,
    ticks: CLEAR_TICKS,
    since: 0,
    name: String::new(),
    balance: None,
    loaded: false,
});

fn profile() -> std::sync::MutexGuard<'static, Profile> {
    let mut p = PROFILE.lock().unwrap_or_else(|e| e.into_inner());
    if !p.loaded {
        p.loaded = true;
        p.rank = "Member".to_string();
        if let Ok(text) = std::fs::read_to_string(Game::game_dir().join(FILE)) {
            for line in text.lines() {
                if let Some(r) = line.strip_prefix("rank=") {
                    if !r.trim().is_empty() {
                        p.rank = r.trim().to_string();
                    }
                } else if let Some(v) = line.strip_prefix("panel=") {
                    p.panel = v.trim() != "0";
                } else if let Some(v) = line.strip_prefix("clear=") {
                    p.clear = v.trim() != "0";
                }
            }
        }
    }
    p
}

fn save(p: &Profile) {
    let text = format!(
        "rank={}\npanel={}\nclear={}\n",
        p.rank,
        u8::from(p.panel),
        u8::from(p.clear)
    );
    let _ = std::fs::write(Game::game_dir().join(FILE), text);
}

/// 1234567 as `1,234,567`.
fn grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

fn clock(ticks: u32) -> String {
    let secs = ticks.div_ceil(20);
    format!("{}:{:02}", secs / 60, secs % 60)
}

impl Game<'_> {
    fn starling_profile_say(&mut self, text: String) {
        self.system_message(horizon_client::text::Text::literal(text));
    }

    /// Once a tick: the countdown of Clear Drop and, now and then, the numbers of the panel.
    pub(super) fn starling_profile_tick(&mut self) {
        // A server owns its own items.
        if !self.has_singleplayer_server() {
            return;
        }
        let (refresh, fire, warn, ting) = {
            let mut p = profile();
            let refresh = p.since % 20 == 0;
            p.since += 1;
            let (mut fire, mut warn, mut ting) = (false, None, false);
            if p.clear {
                p.ticks = p.ticks.saturating_sub(1);
                if p.ticks == 0 {
                    fire = true;
                    p.ticks = CLEAR_TICKS;
                } else if p.ticks == 600 {
                    warn = Some(30);
                } else if p.ticks == 400 {
                    warn = Some(20);
                } else if p.ticks == 200 {
                    warn = Some(10);
                }
                // A ting at 20 s (twice), at 10 s and for each of the last 5 s.
                ting = matches!(p.ticks, 400 | 390 | 200 | 100 | 80 | 60 | 40 | 20);
            }
            (refresh, fire, warn, ting)
        };
        if refresh {
            let name = self.options.player_name().to_string();
            let board = &self.score.board;
            let balance = board
                .score(&name, "money")
                .or_else(|| board.score("Player", "money"))
                .map(|s| i64::from(s.value));
            let mut p = profile();
            p.name = name;
            p.balance = balance;
        }
        if ting {
            self.player_menu_sound("minecraft:block.note_block.pling");
        }
        if let Some(secs) = warn {
            self.starling_profile_say(format!("Clear Drop dalam {secs} detik. Ambil barangmu!"));
        }
        if fire {
            self.starling_clear_drops();
        }
    }

    /// Removes every dropped item.
    fn starling_clear_drops(&mut self) {
        let n = self.dropped.len();
        if n > 0 {
            let _ = self.as_console(|g| g.run_command_quietly("kill @e[type=minecraft:item]"));
        }
        self.starling_profile_say(format!("Clear Drop: {n} item dihapus."));
    }

    /// `.rank`, `.profil` and `.cleardrop` from the chat. True when the line was one of them.
    pub(super) fn starling_profile_command(&mut self, message: &str) -> bool {
        // Own world only: on a server the line goes to the server as it is.
        if !self.has_singleplayer_server() {
            return false;
        }
        let (word, arg) = match message.split_once(' ') {
            Some((w, a)) => (w, a.trim()),
            None => (message, ""),
        };
        match word {
            ".rank" => {
                let mut p = profile();
                if arg.is_empty() {
                    let text = format!("Rank: {}. Ganti dengan .rank NAMA", p.rank);
                    drop(p);
                    self.starling_profile_say(text);
                } else {
                    p.rank = arg.replace('\n', " ").chars().take(20).collect();
                    save(&p);
                    let text = format!("Rank sekarang: {}", p.rank);
                    drop(p);
                    self.starling_profile_say(text);
                }
            }
            ".profil" => {
                let mut p = profile();
                p.panel = !p.panel;
                save(&p);
                let text = format!("Panel profil: {}", if p.panel { "tampil" } else { "sembunyi" });
                drop(p);
                self.starling_profile_say(text);
            }
            ".cleardrop" => {
                if arg == "now" {
                    profile().ticks = CLEAR_TICKS;
                    self.starling_clear_drops();
                } else {
                    let mut p = profile();
                    p.clear = !p.clear;
                    p.ticks = CLEAR_TICKS;
                    save(&p);
                    let text = format!(
                        "Clear Drop: {}",
                        if p.clear { "aktif (tiap 5 menit)" } else { "mati" }
                    );
                    drop(p);
                    self.starling_profile_say(text);
                }
            }
            _ => return false,
        }
        true
    }

    /// The profile panel, top right.
    pub(super) fn starling_draw_profile(&self, batch: &mut HudBatch) {
        // Own world only: a server draws its own panels.
        if !self.has_singleplayer_server() {
            return;
        }
        let p = profile();
        if !p.panel {
            return;
        }
        let name = if p.name.is_empty() {
            "Player".to_string()
        } else {
            p.name.clone()
        };
        let balance = p.balance.map_or("-".to_string(), grouped);
        let mut rows: Vec<(&str, String, u32)> = vec![
            ("Nama", name, 0xFFFF_AA00),
            ("Rank", p.rank.clone(), 0xFF55_FFFF),
            ("Balance", balance, 0xFF55_FF55),
        ];
        if p.clear {
            let color = if p.ticks <= 600 { 0xFFFF_5555 } else { 0xFFFF_FFFF };
            rows.push(("Clear Drop", clock(p.ticks), color));
        }
        let font = &self.gui.atlas.font;
        let label_w = rows
            .iter()
            .map(|r| font.width(r.0) as i32)
            .max()
            .unwrap_or(0)
            + 6;
        let title = "Profil";
        let body = rows
            .iter()
            .map(|r| label_w + font.width(&r.1) as i32)
            .max()
            .unwrap_or(0)
            .max(font.width(title) as i32);
        let (w, pad, line) = (body + 8, 4, 10);
        let right = batch.width as i32 - 3;
        let left = right - w;
        let top = 26;
        let bottom = top + pad * 2 + line * (rows.len() as i32 + 1);
        let text = |s: &str, x: i32, y: i32, color: u32| GuiDraw::Text {
            text: horizon_client::text::Text::literal(s),
            x,
            y,
            color,
            shadow: true,
        };
        let mut draws = vec![
            GuiDraw::Fill {
                x0: left,
                y0: top,
                x1: right,
                y1: bottom,
                color: 0x7000_0000,
            },
            GuiDraw::Fill {
                x0: left,
                y0: top,
                x1: right,
                y1: top + 1,
                color: 0xFFFF_AA00,
            },
            text(title, left + 4, top + pad, 0xFFFF_AA00),
        ];
        for (i, (label, value, color)) in rows.iter().enumerate() {
            let y = top + pad + line * (i as i32 + 1);
            draws.push(text(label, left + 4, y, 0xFFAA_AAAA));
            draws.push(text(value, left + 4 + label_w, y, *color));
        }
        hud_layout::paint(batch, &self.gui.atlas, &draws);
    }
}
