//! Chest shop: `.shop` opens a chest screen whose slots are the shop's goods; a click buys one.
//! The player edits it with `.shop add / remove / price / list / clear / currency`. The goods are
//! kept in `starling-shop.txt` in the game folder. Own world only: nothing here talks to a server.
//!
//! The screen is a stand-in chest at a placeholder key (as a chest boat's is). Every click on it
//! is taken here, so nothing moves by hand; a shop item that still ends up in a hand is removed.
use super::*;
use horizon_core::nbt::Tag;
use std::sync::Mutex;

/// Where the stand-in chest lives (a cart's key row, so it never counts as a block).
const SHOP_KEY: (i32, i32, i32) = (i32::MAX - 17, super::minecarts::CART_KEY_Y, i32::MAX);
/// Starts the name of every shop display stack, so they can be told apart.
const TAG: &str = "[Toko] ";
const SLOTS: usize = 27;

#[derive(Clone)]
struct Entry {
    item: String,
    count: u32,
    price: u32,
}

struct Shop {
    currency: String,
    entries: Vec<Entry>,
    loaded: bool,
}

static SHOP: Mutex<Shop> = Mutex::new(Shop {
    currency: String::new(),
    entries: Vec::new(),
    loaded: false,
});

fn shop() -> std::sync::MutexGuard<'static, Shop> {
    let mut s = SHOP.lock().unwrap_or_else(|e| e.into_inner());
    if !s.loaded {
        s.loaded = true;
        s.currency = "minecraft:emerald".to_string();
        let path = Game::game_dir().join("starling-shop.txt");
        if let Ok(text) = std::fs::read_to_string(path) {
            for line in text.lines() {
                if let Some(c) = line.strip_prefix("currency=") {
                    if !c.trim().is_empty() {
                        s.currency = c.trim().to_string();
                    }
                    continue;
                }
                let mut p = line.split('|');
                if let (Some(item), Some(count), Some(price)) = (p.next(), p.next(), p.next())
                    && let (Ok(count), Ok(price)) = (count.parse(), price.parse())
                    && s.entries.len() < SLOTS
                {
                    s.entries.push(Entry {
                        item: item.to_string(),
                        count,
                        price,
                    });
                }
            }
        }
    }
    s
}

fn save(s: &Shop) {
    let mut text = format!("currency={}\n", s.currency);
    for e in &s.entries {
        text.push_str(&format!("{}|{}|{}\n", e.item, e.count, e.price));
    }
    let _ = std::fs::write(Game::game_dir().join("starling-shop.txt"), text);
}

fn short(id: &str) -> &str {
    id.split(':').next_back().unwrap_or(id)
}

fn is_display(stack: &ItemStack) -> bool {
    stack
        .data()
        .and_then(|d| d.custom_name.as_ref())
        .is_some_and(|t| match t {
            Tag::String(s) => String::from_utf16_lossy(&s.0).starts_with(TAG),
            _ => false,
        })
}

impl Game<'_> {
    fn shop_say(&mut self, text: String) {
        self.system_message(horizon_client::text::Text::literal(text));
    }

    /// Whether the shop screen is the one open.
    pub(super) fn shop_active(&self) -> bool {
        self.container == Some(SHOP_KEY) && self.screen == Screen::Inventory
    }

    fn shop_display(entry: &Entry, currency: &str) -> ItemStack {
        let mut stack = ItemStack::new(&entry.item, entry.count);
        let name = format!(
            "{TAG}{} x{} | Harga: {} {}",
            short(&entry.item),
            entry.count,
            entry.price,
            short(currency)
        );
        stack.data_mut().custom_name = Some(Tag::String(name.as_str().into()));
        stack
    }

    fn open_shop(&mut self) {
        let (entries, currency) = {
            let s = shop();
            (s.entries.clone(), s.currency.clone())
        };
        let mut slots: Vec<Option<ItemStack>> = vec![None; SLOTS];
        for (i, e) in entries.iter().take(SLOTS).enumerate() {
            slots[i] = Some(Self::shop_display(e, &currency));
        }
        self.world
            .block_entities
            .insert(SHOP_KEY, horizon_client::containers::BlockEntity::Chest(slots));
        self.container = Some(SHOP_KEY);
        self.set_screen(Screen::Inventory);
        self.capture(false);
        self.right = false;
    }

    /// Removes every shop display stack from the player's hands and inventory.
    pub(super) fn shop_clean(&mut self) {
        if self.carried.as_ref().is_some_and(is_display) {
            self.carried = None;
        }
        for slot in self
            .inventory
            .iter_mut()
            .chain(self.craft_grid.iter_mut())
            .chain(std::iter::once(&mut self.offhand))
        {
            if slot.as_ref().is_some_and(is_display) {
                *slot = None;
            }
        }
    }

    /// Called when the container closes: drops the stand-in chest.
    pub(super) fn shop_cleanup(&mut self) {
        if self.world.block_entities.contains_key(&SHOP_KEY) && self.container != Some(SHOP_KEY) {
            self.world.block_entities.remove(&SHOP_KEY);
        }
    }

    /// A press on the shop screen: a click on a good buys it. True when the shop took the press.
    pub(super) fn shop_press(&mut self) -> bool {
        if !self.shop_active() {
            return false;
        }
        let (slot, _) = self.inventory_target();
        self.shop_clean();
        if let Some(slot) = slot
            && slot >= 300
        {
            self.shop_buy(slot - 300);
        }
        true
    }

    fn shop_count(&self, id: &str) -> u32 {
        self.inventory
            .iter()
            .flatten()
            .chain(self.offhand.iter())
            .filter(|s| &*s.item == id && s.extra.is_none())
            .map(|s| s.count)
            .sum()
    }

    fn shop_take(&mut self, id: &str, n: u32) {
        let mut left = n;
        for slot in self
            .inventory
            .iter_mut()
            .chain(std::iter::once(&mut self.offhand))
        {
            if left == 0 {
                break;
            }
            let Some(s) = slot.as_mut() else { continue };
            if &*s.item != id || s.extra.is_some() {
                continue;
            }
            let t = left.min(s.count);
            s.count -= t;
            left -= t;
            if s.count == 0 {
                *slot = None;
            }
        }
    }

    fn shop_buy(&mut self, index: usize) {
        let (entry, currency) = {
            let s = shop();
            let Some(e) = s.entries.get(index) else {
                return;
            };
            (e.clone(), s.currency.clone())
        };
        if self.shop_count(&currency) < entry.price {
            self.player_menu_sound("minecraft:entity.villager.no");
            self.shop_say(format!(
                "Uang tidak cukup: butuh {} {}.",
                entry.price,
                short(&currency)
            ));
            return;
        }
        self.shop_take(&currency, entry.price);
        let bought = ItemStack::new(&entry.item, entry.count);
        if let Some(rest) = self.add_stack_to_inventory(bought) {
            // No room for all of it: take back what went in and return the money.
            self.shop_take(&entry.item, entry.count - rest.count);
            let _ = self.add_stack_to_inventory(ItemStack::new(&currency, entry.price));
            self.player_menu_sound("minecraft:entity.villager.no");
            self.shop_say("Inventori penuh.".to_string());
            return;
        }
        self.player_menu_sound("minecraft:entity.experience_orb.pickup");
        self.shop_say(format!(
            "Dibeli: {}x {} (-{} {})",
            entry.count,
            short(&entry.item),
            entry.price,
            short(&currency)
        ));
    }

    /// `.shop ...` from the chat; `rest` is what follows `.shop`.
    pub(super) fn shop_command(&mut self, rest: &str) {
        let args: Vec<&str> = rest.split_whitespace().collect();
        let known = |g: &Self, id: &str| {
            let id: std::sync::Arc<str> = id.into();
            g.res.items().get(&id).is_some()
        };
        let norm = |s: &str| {
            if s.contains(':') {
                s.to_lowercase()
            } else {
                format!("minecraft:{}", s.to_lowercase())
            }
        };
        match args.first().copied() {
            None => {
                if shop().entries.is_empty() {
                    self.shop_say(
                        "Toko kosong. Pegang item lalu ketik .shop add HARGA [JUMLAH] (contoh .shop add 5)."
                            .to_string(),
                    );
                }
                self.open_shop();
            }
            Some("add") => {
                let mut rest = args[1..].iter();
                let first = rest.next().copied();
                let (item, price, count) = match first.map(|f| f.parse::<u32>()) {
                    // `.shop add PRICE [COUNT]`: the item in hand.
                    Some(Ok(price)) => {
                        let count = rest.next().and_then(|c| c.parse().ok()).unwrap_or(1);
                        let Some(held) = self.inventory.get(self.selected).and_then(|s| s.as_ref())
                        else {
                            self.shop_say("Pegang item di tangan dulu.".to_string());
                            return;
                        };
                        (held.item.to_string(), price, count)
                    }
                    // `.shop add ITEM PRICE [COUNT]`.
                    Some(Err(_)) => {
                        let price = rest.next().and_then(|p| p.parse::<u32>().ok());
                        let Some(price) = price else {
                            self.shop_say("Pakai: .shop add ITEM HARGA [JUMLAH]".to_string());
                            return;
                        };
                        let count = rest.next().and_then(|c| c.parse().ok()).unwrap_or(1);
                        (norm(first.unwrap_or_default()), price, count)
                    }
                    None => {
                        self.shop_say(
                            "Pakai: .shop add HARGA [JUMLAH] (item di tangan) atau .shop add ITEM HARGA [JUMLAH]"
                                .to_string(),
                        );
                        return;
                    }
                };
                if !known(self, &item) {
                    self.shop_say(format!("Item tidak dikenal: {item}"));
                    return;
                }
                let id: std::sync::Arc<str> = item.as_str().into();
                let max = self.res.items().get(&id).map_or(64, |i| i.max_stack).max(1);
                let count = count.clamp(1, max);
                let mut s = shop();
                if s.entries.len() >= SLOTS {
                    drop(s);
                    self.shop_say(format!("Toko penuh ({SLOTS} item). Hapus dulu dengan .shop remove N."));
                    return;
                }
                s.entries.push(Entry {
                    item: item.clone(),
                    count,
                    price: price.min(1_000_000),
                });
                let n = s.entries.len();
                save(&s);
                drop(s);
                self.shop_say(format!("Ditambah #{n}: {count}x {} seharga {price}.", short(&item)));
            }
            Some("remove") => {
                let n: usize = args.get(1).and_then(|n| n.parse().ok()).unwrap_or(0);
                let mut s = shop();
                if n == 0 || n > s.entries.len() {
                    drop(s);
                    self.shop_say("Pakai: .shop remove NOMOR (lihat .shop list)".to_string());
                    return;
                }
                let e = s.entries.remove(n - 1);
                save(&s);
                drop(s);
                self.shop_say(format!("Dihapus: {}.", short(&e.item)));
            }
            Some("price") => {
                let n: usize = args.get(1).and_then(|n| n.parse().ok()).unwrap_or(0);
                let price = args.get(2).and_then(|p| p.parse::<u32>().ok());
                let mut s = shop();
                match (s.entries.get_mut(n.wrapping_sub(1)), price) {
                    (Some(e), Some(price)) => {
                        e.price = price.min(1_000_000);
                        save(&s);
                        drop(s);
                        self.shop_say(format!("Harga #{n} sekarang {price}."));
                    }
                    _ => {
                        drop(s);
                        self.shop_say("Pakai: .shop price NOMOR HARGA".to_string());
                    }
                }
            }
            Some("currency") => match args.get(1) {
                Some(c) => {
                    let id = norm(c);
                    if !known(self, &id) {
                        self.shop_say(format!("Item tidak dikenal: {id}"));
                        return;
                    }
                    let mut s = shop();
                    s.currency = id.clone();
                    save(&s);
                    drop(s);
                    self.shop_say(format!("Mata uang toko: {}.", short(&id)));
                }
                None => {
                    let c = shop().currency.clone();
                    self.shop_say(format!("Mata uang toko: {}. Ganti: .shop currency ITEM", short(&c)));
                }
            },
            Some("list") => {
                let (entries, currency) = {
                    let s = shop();
                    (s.entries.clone(), s.currency.clone())
                };
                if entries.is_empty() {
                    self.shop_say("Toko kosong.".to_string());
                }
                for (i, e) in entries.iter().enumerate() {
                    self.shop_say(format!(
                        "{}. {}x {} - {} {}",
                        i + 1,
                        e.count,
                        short(&e.item),
                        e.price,
                        short(&currency)
                    ));
                }
            }
            Some("clear") => {
                let mut s = shop();
                s.entries.clear();
                save(&s);
                drop(s);
                self.shop_say("Toko dikosongkan.".to_string());
            }
            Some(_) => self.shop_say(
                "Perintah: .shop | add | remove N | price N HARGA | list | clear | currency ITEM"
                    .to_string(),
            ),
        }
    }
}
