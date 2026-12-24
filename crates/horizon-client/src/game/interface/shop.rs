//! Chest shop with categories: `.shop` opens a chest screen whose slots are the shop's categories
//! (Block, Ore, Redstone, your own); a click opens that category's goods, a click on a good buys it.
//! Pays with an item (emerald, ...) or with a scoreboard objective (`money`). Everything is edited
//! with `.shop ...` commands and kept in `starling-shop.txt` in the game folder. Own world only.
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
const FILE: &str = "starling-shop.txt";

#[derive(Clone, PartialEq)]
enum Currency {
    Item(String),
    Score(String),
}

#[derive(Clone)]
struct Entry {
    item: String,
    count: u32,
    price: u32,
}

#[derive(Clone)]
struct Category {
    name: String,
    icon: String,
    /// 0-based slot of the main screen.
    slot: usize,
    items: Vec<Entry>,
}

struct Shop {
    currency: Currency,
    /// 27 (small chest) or 54 (large chest).
    size: usize,
    cats: Vec<Category>,
    /// The category being shown; None: the main screen.
    view: Option<usize>,
    loaded: bool,
}

static SHOP: Mutex<Shop> = Mutex::new(Shop {
    currency: Currency::Score(String::new()),
    size: 27,
    cats: Vec::new(),
    view: None,
    loaded: false,
});

fn cat(name: &str, icon: &str, slot: usize) -> Category {
    Category {
        name: name.to_string(),
        icon: icon.to_string(),
        slot,
        items: Vec::new(),
    }
}

fn path() -> std::path::PathBuf {
    Game::game_dir().join(FILE)
}

fn shop() -> std::sync::MutexGuard<'static, Shop> {
    let mut s = SHOP.lock().unwrap_or_else(|e| e.into_inner());
    if !s.loaded {
        s.loaded = true;
        s.currency = Currency::Score("money".to_string());
        s.cats = vec![
            cat("Block", "minecraft:grass_block", 10),
            cat("Ore", "minecraft:diamond", 13),
            cat("Redstone", "minecraft:redstone", 16),
        ];
        if let Ok(text) = std::fs::read_to_string(path()) {
            let mut cats: Vec<Category> = Vec::new();
            for line in text.lines() {
                let p: Vec<&str> = line.split('|').collect();
                if let Some(c) = line.strip_prefix("currency=") {
                    let c = c.trim();
                    if let Some(o) = c.strip_prefix("score:") {
                        s.currency = Currency::Score(o.to_string());
                    } else {
                        s.currency = Currency::Item(c.strip_prefix("item:").unwrap_or(c).to_string());
                    }
                } else if let Some(n) = line.strip_prefix("size=") {
                    s.size = if n.trim() == "54" { 54 } else { 27 };
                } else if p.len() == 4 && p[0] == "cat" {
                    cats.push(Category {
                        name: p[1].to_string(),
                        icon: p[2].to_string(),
                        slot: p[3].parse().unwrap_or(0),
                        items: Vec::new(),
                    });
                } else if p.len() == 5 && p[0] == "item" {
                    if let Some(c) = cats.iter_mut().find(|c| c.name == p[1])
                        && let (Ok(count), Ok(price)) = (p[3].parse(), p[4].parse())
                    {
                        c.items.push(Entry {
                            item: p[2].to_string(),
                            count,
                            price,
                        });
                    }
                }
            }
            if !cats.is_empty() {
                s.cats = cats;
            }
        }
    }
    s
}

fn save(s: &Shop) {
    let cur = match &s.currency {
        Currency::Item(i) => format!("item:{i}"),
        Currency::Score(o) => format!("score:{o}"),
    };
    let mut text = format!("currency={cur}\nsize={}\n", s.size);
    for c in &s.cats {
        text.push_str(&format!("cat|{}|{}|{}\n", c.name, c.icon, c.slot));
    }
    for c in &s.cats {
        for e in &c.items {
            text.push_str(&format!("item|{}|{}|{}|{}\n", c.name, e.item, e.count, e.price));
        }
    }
    let _ = std::fs::write(path(), text);
}

fn short(id: &str) -> &str {
    id.split(':').next_back().unwrap_or(id)
}

fn same(a: &str, b: &str) -> bool {
    a.replace('_', " ").eq_ignore_ascii_case(&b.replace('_', " "))
}

fn clean(name: &str) -> String {
    name.replace('|', "").replace('_', " ")
}

fn find(s: &Shop, name: &str) -> Option<usize> {
    s.cats.iter().position(|c| same(&c.name, name))
}

fn names(s: &Shop) -> String {
    s.cats
        .iter()
        .map(|c| c.name.replace(' ', "_"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A free main-screen slot, the middle row first.
fn free_slot(s: &Shop) -> Option<usize> {
    [10, 12, 14, 16, 11, 13, 15, 9, 17]
        .into_iter()
        .chain(0..s.size)
        .find(|i| *i < s.size && !s.cats.iter().any(|c| c.slot == *i))
}

fn named(item: &str, count: u32, name: String) -> ItemStack {
    let mut stack = ItemStack::new(item, count);
    stack.data_mut().custom_name = Some(Tag::String(name.as_str().into()));
    stack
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

fn cur_name(c: &Currency) -> &str {
    match c {
        Currency::Item(i) => short(i),
        Currency::Score(o) => o,
    }
}

/// What the chest shows for the current view.
fn build(s: &Shop) -> Vec<Option<ItemStack>> {
    let mut slots: Vec<Option<ItemStack>> = vec![None; s.size];
    match s.view.and_then(|v| s.cats.get(v)) {
        None => {
            for c in &s.cats {
                if c.slot < s.size {
                    slots[c.slot] = Some(named(
                        &c.icon,
                        1,
                        format!("{TAG}{} ({} item)", c.name, c.items.len()),
                    ));
                }
            }
        }
        Some(c) => {
            for (i, e) in c.items.iter().take(s.size - 1).enumerate() {
                slots[i] = Some(named(
                    &e.item,
                    e.count,
                    format!(
                        "{TAG}{} x{} | Harga: {} {}",
                        short(&e.item),
                        e.count,
                        e.price,
                        cur_name(&s.currency)
                    ),
                ));
            }
            slots[s.size - 1] = Some(named("minecraft:arrow", 1, format!("{TAG}Kembali")));
        }
    }
    slots
}

impl Game<'_> {
    fn shop_say(&mut self, text: String) {
        self.system_message(horizon_client::text::Text::literal(text));
    }

    /// Whether the shop screen is the one open.
    pub(super) fn shop_active(&self) -> bool {
        self.container == Some(SHOP_KEY) && self.screen == Screen::Inventory
    }

    fn shop_balance(&self, c: &Currency) -> i64 {
        match c {
            Currency::Item(i) => i64::from(self.shop_count(i)),
            Currency::Score(o) => self
                .score
                .board
                .score(self.acting_player_name(), o)
                .map_or(0, |s| i64::from(s.value)),
        }
    }

    /// The title of the shop screen.
    pub(super) fn shop_title(&self) -> String {
        let s = shop();
        let money = format!("{}: {}", cur_name(&s.currency), self.shop_balance(&s.currency));
        match s.view.and_then(|v| s.cats.get(v)) {
            None => format!("Toko | {money}"),
            Some(c) => format!("{} | {money}", c.name),
        }
    }

    fn shop_refresh(&mut self) {
        let slots = build(&shop());
        self.world.block_entities.insert(
            SHOP_KEY,
            horizon_client::containers::BlockEntity::Chest(slots),
        );
    }

    fn open_shop(&mut self) {
        shop().view = None;
        self.shop_refresh();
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

    /// A press on the shop screen. True when the shop took the press.
    pub(super) fn shop_press(&mut self) -> bool {
        if !self.shop_active() {
            return false;
        }
        let (slot, _) = self.inventory_target();
        self.shop_clean();
        if let Some(slot) = slot
            && slot >= 300
        {
            self.shop_click(slot - 300);
        }
        true
    }

    fn shop_click(&mut self, index: usize) {
        let action = {
            let mut s = shop();
            match s.view {
                None => match s.cats.iter().position(|c| c.slot == index) {
                    Some(c) => {
                        s.view = Some(c);
                        Some(None)
                    }
                    None => None,
                },
                Some(c) if index + 1 == s.size => {
                    let _ = c;
                    s.view = None;
                    Some(None)
                }
                Some(c) => Some(Some((c, index))),
            }
        };
        match action {
            None => {}
            Some(None) => {
                self.player_menu_sound("minecraft:ui.button.click");
                self.shop_refresh();
            }
            Some(Some((c, i))) => self.shop_buy(c, i),
        }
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

    /// Takes `price` of the currency; false (nothing taken) when it is not there.
    fn shop_pay(&mut self, c: &Currency, price: u32) -> bool {
        if self.shop_balance(c) < i64::from(price) {
            return false;
        }
        match c {
            Currency::Item(i) => self.shop_take(i, price),
            Currency::Score(o) => {
                let holder = self.acting_player_name().to_owned();
                self.score.board.add(&holder, o, -(price as i32));
            }
        }
        true
    }

    fn shop_refund(&mut self, c: &Currency, price: u32) {
        match c {
            Currency::Item(i) => {
                let _ = self.add_stack_to_inventory(ItemStack::new(i, price));
            }
            Currency::Score(o) => {
                let holder = self.acting_player_name().to_owned();
                self.score.board.add(&holder, o, price as i32);
            }
        }
    }

    fn shop_buy(&mut self, cat_index: usize, index: usize) {
        let (entry, currency) = {
            let s = shop();
            let Some(e) = s.cats.get(cat_index).and_then(|c| c.items.get(index)) else {
                return;
            };
            (e.clone(), s.currency.clone())
        };
        if let Currency::Score(o) = &currency
            && self.score.board.objective(o).is_none()
        {
            self.shop_say(format!("Objective '{o}' belum ada. Ketik .shop setup"));
            return;
        }
        if !self.shop_pay(&currency, entry.price) {
            self.player_menu_sound("minecraft:entity.villager.no");
            self.shop_say(format!(
                "Uang tidak cukup: butuh {} {}.",
                entry.price,
                cur_name(&currency)
            ));
            return;
        }
        let bought = ItemStack::new(&entry.item, entry.count);
        if let Some(rest) = self.add_stack_to_inventory(bought) {
            // No room for all of it: take back what went in and return the money.
            self.shop_take(&entry.item, entry.count - rest.count);
            self.shop_refund(&currency, entry.price);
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
            cur_name(&currency)
        ));
        self.shop_refresh();
    }

    /// `.shop ...` from the chat; `rest` is what follows `.shop`.
    pub(super) fn shop_command(&mut self, rest: &str) {
        let args: Vec<&str> = rest.split_whitespace().collect();
        match args.first().copied() {
            None => self.open_shop(),
            Some("add") => self.shop_add(&args[1..]),
            Some("remove") => {
                let n = args.get(2).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
                let mut s = shop();
                let Some(c) = args.get(1).and_then(|c| find(&s, c)) else {
                    let list = names(&s);
                    drop(s);
                    return self.shop_say(format!("Pakai: .shop remove KATEGORI NOMOR. Kategori: {list}"));
                };
                if n == 0 || n > s.cats[c].items.len() {
                    drop(s);
                    return self.shop_say("Nomor tidak ada (lihat .shop list).".to_string());
                }
                let e = s.cats[c].items.remove(n - 1);
                save(&s);
                drop(s);
                self.shop_say(format!("Dihapus: {}.", short(&e.item)));
            }
            Some("price") => {
                let n = args.get(2).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
                let price = args.get(3).and_then(|p| p.parse::<u32>().ok());
                let mut s = shop();
                let Some(c) = args.get(1).and_then(|c| find(&s, c)) else {
                    drop(s);
                    return self.shop_say("Pakai: .shop price KATEGORI NOMOR HARGA".to_string());
                };
                let exists = n >= 1 && n <= s.cats[c].items.len();
                match price {
                    Some(price) if exists => {
                        s.cats[c].items[n - 1].price = price.min(1_000_000);
                        save(&s);
                        drop(s);
                        self.shop_say(format!("Harga #{n} sekarang {price}."));
                    }
                    _ => {
                        drop(s);
                        self.shop_say("Pakai: .shop price KATEGORI NOMOR HARGA".to_string());
                    }
                }
            }
            Some("list") => self.shop_list(args.get(1).copied()),
            Some("clear") => {
                let mut s = shop();
                match args.get(1) {
                    Some(a) if a.eq_ignore_ascii_case("all") => {
                        s.cats.iter_mut().for_each(|c| c.items.clear());
                        save(&s);
                        drop(s);
                        self.shop_say("Semua barang dihapus (kategori tetap).".to_string());
                    }
                    Some(a) => match find(&s, a) {
                        Some(c) => {
                            s.cats[c].items.clear();
                            save(&s);
                            drop(s);
                            self.shop_say("Kategori dikosongkan.".to_string());
                        }
                        None => {
                            drop(s);
                            self.shop_say("Kategori tidak ada.".to_string());
                        }
                    },
                    None => {
                        drop(s);
                        self.shop_say("Pakai: .shop clear KATEGORI (atau all)".to_string());
                    }
                }
            }
            Some("cat") => self.shop_cat(&args[1..]),
            Some("size") => {
                let want = match args.get(1).map(|a| a.to_lowercase()).as_deref() {
                    Some("kecil" | "small" | "27") => 27,
                    Some("besar" | "large" | "54") => 54,
                    _ => {
                        let n = shop().size;
                        return self.shop_say(format!(
                            "Ukuran chest: {n} slot. Ganti: .shop size kecil | besar"
                        ));
                    }
                };
                let mut s = shop();
                if want == 27 && s.cats.iter().any(|c| c.items.len() > 26) {
                    drop(s);
                    return self.shop_say("Ada kategori berisi lebih dari 26 barang; kurangi dulu.".to_string());
                }
                s.size = want;
                for i in 0..s.cats.len() {
                    if s.cats[i].slot >= want {
                        s.cats[i].slot = usize::MAX;
                        s.cats[i].slot = free_slot(&s).unwrap_or(0);
                    }
                }
                save(&s);
                drop(s);
                self.shop_say(format!("Ukuran chest sekarang {want} slot."));
            }
            Some("currency") => self.shop_currency(&args[1..]),
            Some("setup") => {
                let _ = self.as_console(|g| g.run_command("scoreboard objectives add money dummy \"Money\""));
                let _ = self.as_console(|g| g.run_command("scoreboard objectives setdisplay sidebar money"));
                let mut s = shop();
                s.currency = Currency::Score("money".to_string());
                save(&s);
                drop(s);
                self.shop_say("Mata uang toko: scoreboard money (tampil di sidebar). Tambah uang: .shop money add 500".to_string());
            }
            Some("money") => self.shop_money(&args[1..]),
            Some(_) => self.shop_say(
                "Perintah: .shop | add | remove | price | list | clear | cat | size | currency | setup | money"
                    .to_string(),
            ),
        }
    }

    fn shop_known(&self, id: &str) -> bool {
        let id: std::sync::Arc<str> = id.into();
        self.res.items().get(&id).is_some()
    }

    fn shop_add(&mut self, args: &[&str]) {
        let norm = |s: &str| {
            if s.contains(':') {
                s.to_lowercase()
            } else {
                format!("minecraft:{}", s.to_lowercase())
            }
        };
        let cat_index = {
            let s = shop();
            let c = args.first().and_then(|c| find(&s, c));
            if c.is_none() {
                let list = names(&s);
                drop(s);
                return self.shop_say(format!(
                    "Pakai: .shop add KATEGORI HARGA [JUMLAH] atau .shop add KATEGORI ITEM HARGA [JUMLAH]. Kategori: {list}"
                ));
            }
            c.unwrap_or(0)
        };
        let mut rest = args[1..].iter();
        let first = rest.next().copied();
        let (item, price, count) = match first.map(|f| f.parse::<u32>()) {
            // `.shop add CATEGORY PRICE [COUNT]`: the item in hand.
            Some(Ok(price)) => {
                let count = rest.next().and_then(|c| c.parse().ok()).unwrap_or(1);
                let Some(held) = self.inventory.get(self.selected).and_then(|s| s.as_ref()) else {
                    return self.shop_say("Pegang item di tangan dulu.".to_string());
                };
                (held.item.to_string(), price, count)
            }
            // `.shop add CATEGORY ITEM PRICE [COUNT]`.
            Some(Err(_)) => {
                let Some(price) = rest.next().and_then(|p| p.parse::<u32>().ok()) else {
                    return self.shop_say("Pakai: .shop add KATEGORI ITEM HARGA [JUMLAH]".to_string());
                };
                let count = rest.next().and_then(|c| c.parse().ok()).unwrap_or(1);
                (norm(first.unwrap_or_default()), price, count)
            }
            None => {
                return self.shop_say("Pakai: .shop add KATEGORI HARGA [JUMLAH] (item di tangan)".to_string());
            }
        };
        if !self.shop_known(&item) {
            return self.shop_say(format!("Item tidak dikenal: {item}"));
        }
        let id: std::sync::Arc<str> = item.as_str().into();
        let max = self.res.items().get(&id).map_or(64, |i| i.max_stack).max(1);
        let count = count.clamp(1, max);
        let mut s = shop();
        let room = s.size - 1;
        if s.cats[cat_index].items.len() >= room {
            drop(s);
            return self.shop_say(format!("Kategori penuh ({room} barang)."));
        }
        s.cats[cat_index].items.push(Entry {
            item: item.clone(),
            count,
            price: price.min(1_000_000),
        });
        let n = s.cats[cat_index].items.len();
        let name = s.cats[cat_index].name.clone();
        save(&s);
        drop(s);
        self.shop_say(format!("{name} #{n}: {count}x {} seharga {price}.", short(&item)));
    }

    fn shop_list(&mut self, only: Option<&str>) {
        let (cats, currency) = {
            let s = shop();
            (s.cats.clone(), s.currency.clone())
        };
        for (ci, c) in cats.iter().enumerate() {
            if only.is_some_and(|o| !same(&c.name, o)) {
                continue;
            }
            let _ = ci;
            self.shop_say(format!("{} (slot {}, ikon {}):", c.name, c.slot + 1, short(&c.icon)));
            for (i, e) in c.items.iter().enumerate() {
                self.shop_say(format!(
                    "  {}. {}x {} - {} {}",
                    i + 1,
                    e.count,
                    short(&e.item),
                    e.price,
                    cur_name(&currency)
                ));
            }
        }
    }

    fn shop_cat(&mut self, args: &[&str]) {
        match args.first().copied() {
            Some("add") => {
                let Some(name) = args.get(1) else {
                    return self.shop_say("Pakai: .shop cat add NAMA [IKON] [SLOT]".to_string());
                };
                let name = clean(name);
                let mut icon = "minecraft:chest".to_string();
                let mut slot: Option<usize> = None;
                for a in &args[2..] {
                    match a.parse::<usize>() {
                        Ok(n) => slot = Some(n),
                        Err(_) => {
                            icon = if a.contains(':') {
                                a.to_lowercase()
                            } else {
                                format!("minecraft:{}", a.to_lowercase())
                            }
                        }
                    }
                }
                if !self.shop_known(&icon) {
                    return self.shop_say(format!("Ikon tidak dikenal: {icon}"));
                }
                let mut s = shop();
                if find(&s, &name).is_some() {
                    drop(s);
                    return self.shop_say("Kategori itu sudah ada.".to_string());
                }
                let slot = match slot {
                    Some(n) if (1..=s.size).contains(&n) => {
                        if s.cats.iter().any(|c| c.slot == n - 1) {
                            drop(s);
                            return self.shop_say(format!("Slot {n} sudah dipakai."));
                        }
                        n - 1
                    }
                    Some(_) => {
                        let size = s.size;
                        drop(s);
                        return self.shop_say(format!("Slot harus 1 sampai {size}."));
                    }
                    None => match free_slot(&s) {
                        Some(n) => n,
                        None => {
                            drop(s);
                            return self.shop_say("Tidak ada slot kosong.".to_string());
                        }
                    },
                };
                s.cats.push(cat(&name, &icon, slot));
                save(&s);
                drop(s);
                self.shop_say(format!("Kategori {name} dibuat di slot {}.", slot + 1));
            }
            Some("remove") => {
                let mut s = shop();
                match args.get(1).and_then(|n| find(&s, n)) {
                    Some(c) => {
                        let c = s.cats.remove(c);
                        save(&s);
                        drop(s);
                        self.shop_say(format!("Kategori {} dihapus.", c.name));
                    }
                    None => {
                        drop(s);
                        self.shop_say("Pakai: .shop cat remove NAMA".to_string());
                    }
                }
            }
            Some("slot") => {
                let mut s = shop();
                let n = args.get(2).and_then(|n| n.parse::<usize>().ok());
                match (args.get(1).and_then(|c| find(&s, c)), n) {
                    (Some(c), Some(n)) if (1..=s.size).contains(&n) => {
                        if s.cats.iter().enumerate().any(|(i, x)| i != c && x.slot == n - 1) {
                            drop(s);
                            return self.shop_say(format!("Slot {n} sudah dipakai."));
                        }
                        s.cats[c].slot = n - 1;
                        save(&s);
                        drop(s);
                        self.shop_say(format!("Slot kategori sekarang {n}."));
                    }
                    _ => {
                        let size = s.size;
                        drop(s);
                        self.shop_say(format!("Pakai: .shop cat slot NAMA NOMOR (1 sampai {size})"));
                    }
                }
            }
            Some("icon") => {
                let icon = args.get(2).map(|a| {
                    if a.contains(':') {
                        a.to_lowercase()
                    } else {
                        format!("minecraft:{}", a.to_lowercase())
                    }
                });
                let known = icon.as_deref().is_some_and(|i| self.shop_known(i));
                let mut s = shop();
                match (args.get(1).and_then(|c| find(&s, c)), icon) {
                    (Some(c), Some(icon)) if known => {
                        s.cats[c].icon = icon;
                        save(&s);
                        drop(s);
                        self.shop_say("Ikon diganti.".to_string());
                    }
                    _ => {
                        drop(s);
                        self.shop_say("Pakai: .shop cat icon NAMA ITEM".to_string());
                    }
                }
            }
            Some("list") | None => self.shop_list(None),
            Some(_) => self.shop_say("Pakai: .shop cat add | remove | slot | icon | list".to_string()),
        }
    }

    fn shop_currency(&mut self, args: &[&str]) {
        let norm = |s: &str| {
            if s.contains(':') {
                s.to_lowercase()
            } else {
                format!("minecraft:{}", s.to_lowercase())
            }
        };
        match (args.first().copied(), args.get(1)) {
            (Some("score"), Some(o)) => {
                let mut s = shop();
                s.currency = Currency::Score((*o).to_string());
                save(&s);
                drop(s);
                self.shop_say(format!("Mata uang toko: scoreboard {o}."));
            }
            (Some("item"), Some(i)) => {
                let id = norm(i);
                if !self.shop_known(&id) {
                    return self.shop_say(format!("Item tidak dikenal: {id}"));
                }
                let mut s = shop();
                s.currency = Currency::Item(id.clone());
                save(&s);
                drop(s);
                self.shop_say(format!("Mata uang toko: item {}.", short(&id)));
            }
            _ => {
                let c = shop().currency.clone();
                let text = match c {
                    Currency::Item(i) => format!("item {}", short(&i)),
                    Currency::Score(o) => format!("scoreboard {o}"),
                };
                self.shop_say(format!(
                    "Mata uang toko: {text}. Ganti: .shop currency score NAMA | .shop currency item ITEM"
                ));
            }
        }
    }

    fn shop_money(&mut self, args: &[&str]) {
        let currency = shop().currency.clone();
        let Currency::Score(o) = currency else {
            return self.shop_say("Mata uang toko berupa item, bukan scoreboard. Pakai .shop setup".to_string());
        };
        if self.score.board.objective(&o).is_none() {
            return self.shop_say(format!("Objective '{o}' belum ada. Ketik .shop setup"));
        }
        let holder = self.acting_player_name().to_owned();
        if let (Some("add"), Some(n)) = (args.first().copied(), args.get(1).and_then(|n| n.parse::<i32>().ok())) {
            self.score.board.add(&holder, &o, n);
        }
        let now = self.shop_balance(&Currency::Score(o.clone()));
        self.shop_say(format!("{o}: {now}"));
    }
}
