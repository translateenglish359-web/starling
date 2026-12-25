//! Chest shop with categories. `.shop` opens the shop: a chest screen whose slots are the
//! categories (Block, Ore, Redstone, your own); a click opens a category, a click on a good buys
//! it. `.shop menu` opens the same kind of chest screen as a settings menu where everything is set
//! by clicking: categories, their icon, name and place, the goods and their price, the chest size
//! and the money. Pays with a scoreboard objective (`money`) or with an item. The settings are kept
//! in `starling-shop.txt` in the game folder. Own world only.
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

/// What the chest shows now.
#[derive(Clone, Copy, PartialEq)]
enum View {
    /// The shop's categories.
    Shop,
    /// The goods of a category.
    Cat(usize),
    /// Settings: the home page.
    Home,
    /// Settings: the list of categories.
    Cats,
    /// Settings of one category.
    CatSet(usize),
    /// Settings: pick the new slot of a category.
    Slots(usize),
    /// Settings: the goods of a category.
    Items(usize),
    /// Settings of one good.
    Item(usize, usize),
}

/// A text the chat is waiting for.
#[derive(Clone, Copy)]
enum Prompt {
    NewCat,
    Rename(usize),
    Price(usize, usize),
}

struct Shop {
    currency: Currency,
    /// 27 (small chest) or 54 (large chest).
    size: usize,
    cats: Vec<Category>,
    view: View,
    /// Where `.shop menu` goes back to.
    last_admin: View,
    /// The scoreboard name the money is under.
    holder: String,
    prompt: Option<Prompt>,
    /// A delete button waiting for its second click.
    arm: Option<(View, usize)>,
    loaded: bool,
}

static SHOP: Mutex<Shop> = Mutex::new(Shop {
    currency: Currency::Score(String::new()),
    size: 27,
    cats: Vec::new(),
    view: View::Shop,
    last_admin: View::Home,
    holder: String::new(),
    prompt: None,
    arm: None,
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

/// Slots of the chest that hold categories or goods; the last two are buttons.
fn usable(s: &Shop) -> usize {
    s.size - 2
}

/// A free main-screen slot, the middle row first.
fn free_slot(s: &Shop) -> Option<usize> {
    let max = usable(s);
    [10, 12, 14, 16, 11, 13, 15, 9, 17]
        .into_iter()
        .chain(0..max)
        .find(|i| *i < max && !s.cats.iter().any(|c| c.slot == *i))
}

/// Puts every category on a slot of its own inside the chest.
fn normalize(s: &mut Shop) {
    let max = usable(s);
    for i in 0..s.cats.len() {
        let slot = s.cats[i].slot;
        let taken = s.cats[..i].iter().any(|c| c.slot == slot);
        if slot >= max || taken {
            s.cats[i].slot = usize::MAX;
            s.cats[i].slot = free_slot(s).unwrap_or(0);
        }
    }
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
        normalize(&mut s);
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

fn clean(name: &str) -> String {
    name.replace('|', "").trim().chars().take(24).collect()
}

fn cat_at(s: &Shop, slot: usize) -> Option<usize> {
    s.cats.iter().position(|c| c.slot == slot)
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

/// A button: an item with a name.
fn button(slots: &mut [Option<ItemStack>], at: usize, item: &str, name: String) {
    if let Some(slot) = slots.get_mut(at) {
        *slot = Some(named(item, 1, format!("{TAG}{name}")));
    }
}

/// What the chest shows for the current view.
fn build(s: &Shop) -> Vec<Option<ItemStack>> {
    let size = s.size;
    let (back, extra, max) = (size - 1, size - 2, usable(s));
    let mut slots: Vec<Option<ItemStack>> = vec![None; size];
    let sure = |view: View, slot: usize, text: &str| {
        if s.arm == Some((view, slot)) {
            "Yakin? Klik sekali lagi".to_string()
        } else {
            text.to_string()
        }
    };
    let good = |e: &Entry| {
        format!(
            "{} x{} | Harga: {} {}",
            short(&e.item),
            e.count,
            e.price,
            cur_name(&s.currency)
        )
    };
    match s.view {
        View::Shop => {
            for c in &s.cats {
                button(
                    &mut slots,
                    c.slot,
                    &c.icon,
                    format!("{} ({} item)", c.name, c.items.len()),
                );
            }
        }
        View::Cat(c) => {
            if let Some(c) = s.cats.get(c) {
                for (i, e) in c.items.iter().take(max).enumerate() {
                    button(&mut slots, i, &e.item, good(e));
                    if let Some(Some(st)) = slots.get_mut(i) {
                        st.count = e.count;
                    }
                }
            }
            button(&mut slots, back, "minecraft:arrow", "Kembali".to_string());
        }
        View::Home => {
            button(&mut slots, 10, "minecraft:chest", "Atur kategori".to_string());
            let big = if size == 54 { "Besar (54)" } else { "Kecil (27)" };
            button(
                &mut slots,
                12,
                "minecraft:ender_chest",
                format!("Ukuran chest: {big} - klik untuk ganti"),
            );
            let money = match &s.currency {
                Currency::Score(o) => format!("scoreboard {o}"),
                Currency::Item(i) => format!("item {}", short(i)),
            };
            button(
                &mut slots,
                14,
                "minecraft:gold_ingot",
                format!("Mata uang sekarang: {money}. Klik: pakai scoreboard money"),
            );
            button(
                &mut slots,
                15,
                "minecraft:emerald",
                "Klik: pakai item di tangan sebagai uang".to_string(),
            );
            button(&mut slots, 16, "minecraft:gold_block", "Tambah uang +1000".to_string());
            button(&mut slots, 22, "minecraft:emerald_block", "Buka toko".to_string());
        }
        View::Cats => {
            for c in &s.cats {
                button(&mut slots, c.slot, &c.icon, format!("{} - klik untuk atur", c.name));
            }
            button(&mut slots, extra, "minecraft:nether_star", "Kategori baru".to_string());
            button(&mut slots, back, "minecraft:arrow", "Kembali".to_string());
        }
        View::CatSet(c) => {
            if let Some(c) = s.cats.get(c) {
                button(
                    &mut slots,
                    10,
                    &c.icon,
                    "Ganti ikon: pegang item lalu klik".to_string(),
                );
                button(&mut slots, 12, "minecraft:name_tag", format!("Ganti nama ({})", c.name));
                button(
                    &mut slots,
                    14,
                    "minecraft:compass",
                    format!("Pindah slot (sekarang {})", c.slot + 1),
                );
                button(
                    &mut slots,
                    16,
                    "minecraft:chest",
                    format!("Atur barang ({})", c.items.len()),
                );
                button(
                    &mut slots,
                    22,
                    "minecraft:tnt",
                    sure(s.view, 22, "Hapus kategori ini"),
                );
            }
            button(&mut slots, back, "minecraft:arrow", "Kembali".to_string());
        }
        View::Slots(c) => {
            for i in 0..max {
                match cat_at(s, i) {
                    Some(k) if k == c => button(
                        &mut slots,
                        i,
                        &s.cats[k].icon,
                        format!("{} (di sini sekarang)", s.cats[k].name),
                    ),
                    Some(k) => button(&mut slots, i, &s.cats[k].icon, format!("{} (terisi)", s.cats[k].name)),
                    None => button(
                        &mut slots,
                        i,
                        "minecraft:light_gray_stained_glass_pane",
                        format!("Pindah ke slot {}", i + 1),
                    ),
                }
            }
            button(&mut slots, back, "minecraft:arrow", "Kembali".to_string());
        }
        View::Items(c) => {
            if let Some(c) = s.cats.get(c) {
                for (i, e) in c.items.iter().take(max).enumerate() {
                    button(&mut slots, i, &e.item, format!("{} - klik untuk atur", good(e)));
                }
            }
            button(
                &mut slots,
                extra,
                "minecraft:nether_star",
                "Tambah barang: pegang item lalu klik".to_string(),
            );
            button(&mut slots, back, "minecraft:arrow", "Kembali".to_string());
        }
        View::Item(c, k) => {
            if let Some(e) = s.cats.get(c).and_then(|c| c.items.get(k)) {
                button(&mut slots, 4, &e.item, good(e));
                button(
                    &mut slots,
                    10,
                    "minecraft:gold_nugget",
                    format!("Harga: {} - klik lalu ketik harga baru di chat", e.price),
                );
                button(
                    &mut slots,
                    12,
                    "minecraft:paper",
                    format!("Jumlah: {} - kiri +1, kanan -1", e.count),
                );
                button(
                    &mut slots,
                    16,
                    "minecraft:barrier",
                    sure(s.view, 16, "Hapus barang ini"),
                );
            }
            button(&mut slots, back, "minecraft:arrow", "Kembali".to_string());
        }
    }
    slots
}

/// What a click asks of the game itself (the state was changed under the lock).
enum Act {
    None,
    Refresh,
    Buy(usize, usize),
    Resize,
    CurrencyMoney,
    CurrencyHeld,
    AddMoney,
    IconFromHeld(usize),
    AddFromHeld(usize),
    Count(usize, usize, i32),
    Ask(Prompt, &'static str),
    Say(&'static str),
}

impl Game<'_> {
    fn shop_say(&mut self, text: String) {
        self.system_message(horizon_client::text::Text::literal(text));
    }

    /// Whether the shop screen is the one open.
    pub(super) fn shop_active(&self) -> bool {
        self.container == Some(SHOP_KEY) && self.screen == Screen::Inventory
    }

    /// Rows of the shop's chest.
    pub(super) fn shop_rows(&self) -> usize {
        shop().size / 9
    }

    /// The scoreboard name the player's money is under: the account name, or `Player` when that
    /// is where the score is kept.
    fn shop_holder(&self) -> String {
        let real = self.options.player_name();
        let mut s = shop();
        let objective = match &s.currency {
            Currency::Score(o) => o.clone(),
            Currency::Item(_) => String::new(),
        };
        let board = &self.score.board;
        let holder = if board.score(&real, &objective).is_some() {
            real
        } else if board.score("Player", &objective).is_some() {
            "Player".to_string()
        } else {
            real
        };
        s.holder = holder.clone();
        holder
    }

    fn shop_balance(&self, c: &Currency, holder: &str) -> i64 {
        match c {
            Currency::Item(i) => i64::from(self.shop_count(i)),
            Currency::Score(o) => self
                .score
                .board
                .score(holder, o)
                .map_or(0, |s| i64::from(s.value)),
        }
    }

    /// The title of the shop screen.
    pub(super) fn shop_title(&self) -> String {
        let s = shop();
        let money = format!(
            "{}: {}",
            cur_name(&s.currency),
            self.shop_balance(&s.currency, &s.holder)
        );
        let name = |c: usize| s.cats.get(c).map_or(String::new(), |c| c.name.clone());
        match s.view {
            View::Shop => format!("Toko | {money}"),
            View::Cat(c) => format!("{} | {money}", name(c)),
            View::Home => "Pengaturan toko".to_string(),
            View::Cats => "Pengaturan > Kategori".to_string(),
            View::CatSet(c) => format!("Atur: {}", name(c)),
            View::Slots(c) => format!("Pilih slot: {}", name(c)),
            View::Items(c) => format!("Barang: {}", name(c)),
            View::Item(..) => "Atur barang".to_string(),
        }
    }

    fn shop_refresh(&mut self) {
        let slots = build(&shop());
        self.world.block_entities.insert(
            SHOP_KEY,
            horizon_client::containers::BlockEntity::Chest(slots),
        );
    }

    fn open_shop(&mut self, view: View) {
        self.shop_holder();
        {
            let mut s = shop();
            s.view = view;
            s.arm = None;
            if !matches!(view, View::Shop | View::Cat(_)) {
                s.last_admin = view;
            }
        }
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
    pub(super) fn shop_press(&mut self, right: bool) -> bool {
        if !self.shop_active() {
            return false;
        }
        let (slot, _) = self.inventory_target();
        self.shop_clean();
        if let Some(slot) = slot
            && slot >= 300
        {
            self.shop_click(slot - 300, right);
        }
        true
    }

    fn shop_click(&mut self, index: usize, right: bool) {
        let act = {
            let mut s = shop();
            let size = s.size;
            let (back, extra, max) = (size - 1, size - 2, usable(&s));
            let view = s.view;
            let armed = s.arm.take() == Some((view, index));
            let mut act = Act::None;
            match view {
                View::Shop => {
                    if let Some(c) = cat_at(&s, index) {
                        s.view = View::Cat(c);
                        act = Act::Refresh;
                    }
                }
                View::Cat(c) => {
                    if index == back {
                        s.view = View::Shop;
                        act = Act::Refresh;
                    } else if index < s.cats.get(c).map_or(0, |c| c.items.len().min(max)) {
                        act = Act::Buy(c, index);
                    }
                }
                View::Home => {
                    act = match index {
                        10 => {
                            s.view = View::Cats;
                            Act::Refresh
                        }
                        12 => {
                            if size == 54 && s.cats.iter().any(|c| c.items.len() > 25) {
                                Act::Say("Ada kategori berisi lebih dari 25 barang; kurangi dulu.")
                            } else {
                                s.size = if size == 54 { 27 } else { 54 };
                                normalize(&mut s);
                                save(&s);
                                Act::Resize
                            }
                        }
                        14 => Act::CurrencyMoney,
                        15 => Act::CurrencyHeld,
                        16 => Act::AddMoney,
                        22 => {
                            s.view = View::Shop;
                            Act::Refresh
                        }
                        _ => Act::None,
                    };
                }
                View::Cats => {
                    if index == back {
                        s.view = View::Home;
                        act = Act::Refresh;
                    } else if index == extra {
                        act = Act::Ask(Prompt::NewCat, "Ketik nama kategori baru di chat (ketik batal untuk membatalkan).");
                    } else if let Some(c) = cat_at(&s, index) {
                        s.view = View::CatSet(c);
                        act = Act::Refresh;
                    }
                }
                View::CatSet(c) => match index {
                    _ if index == back => {
                        s.view = View::Cats;
                        act = Act::Refresh;
                    }
                    10 => act = Act::IconFromHeld(c),
                    12 => {
                        act = Act::Ask(Prompt::Rename(c), "Ketik nama baru kategori di chat (ketik batal untuk membatalkan).");
                    }
                    14 => {
                        s.view = View::Slots(c);
                        act = Act::Refresh;
                    }
                    16 => {
                        s.view = View::Items(c);
                        act = Act::Refresh;
                    }
                    22 => {
                        if armed {
                            if c < s.cats.len() {
                                s.cats.remove(c);
                            }
                            s.view = View::Cats;
                            save(&s);
                        } else {
                            s.arm = Some((view, index));
                        }
                        act = Act::Refresh;
                    }
                    _ => {}
                },
                View::Slots(c) => {
                    if index == back {
                        s.view = View::CatSet(c);
                        act = Act::Refresh;
                    } else if index < max && cat_at(&s, index).is_none() && c < s.cats.len() {
                        s.cats[c].slot = index;
                        s.view = View::CatSet(c);
                        save(&s);
                        act = Act::Refresh;
                    }
                }
                View::Items(c) => {
                    if index == back {
                        s.view = View::CatSet(c);
                        act = Act::Refresh;
                    } else if index == extra {
                        act = Act::AddFromHeld(c);
                    } else if index < s.cats.get(c).map_or(0, |c| c.items.len().min(max)) {
                        s.view = View::Item(c, index);
                        act = Act::Refresh;
                    }
                }
                View::Item(c, k) => match index {
                    _ if index == back => {
                        s.view = View::Items(c);
                        act = Act::Refresh;
                    }
                    10 => {
                        act = Act::Ask(Prompt::Price(c, k), "Ketik harga baru di chat, angka saja (ketik batal untuk membatalkan).");
                    }
                    12 => act = Act::Count(c, k, if right { -1 } else { 1 }),
                    16 => {
                        if armed {
                            if let Some(cat) = s.cats.get_mut(c)
                                && k < cat.items.len()
                            {
                                cat.items.remove(k);
                            }
                            s.view = View::Items(c);
                            save(&s);
                        } else {
                            s.arm = Some((view, index));
                        }
                        act = Act::Refresh;
                    }
                    _ => {}
                },
            }
            act
        };
        match act {
            Act::None => {}
            Act::Refresh => {
                self.player_menu_sound("minecraft:ui.button.click");
                self.shop_refresh();
            }
            Act::Buy(c, i) => self.shop_buy(c, i),
            Act::Resize => {
                // The chest changes its rows: close it and open it again.
                let view = shop().view;
                self.close_container();
                self.open_shop(view);
            }
            Act::CurrencyMoney => {
                self.shop_setup_money();
                shop().currency = Currency::Score("money".to_string());
                save(&shop());
                self.shop_holder();
                self.shop_say("Mata uang toko: scoreboard money.".to_string());
                self.shop_refresh();
            }
            Act::CurrencyHeld => match self.shop_held() {
                Some(id) => {
                    shop().currency = Currency::Item(id.clone());
                    save(&shop());
                    self.shop_say(format!("Mata uang toko: item {}.", short(&id)));
                    self.shop_refresh();
                }
                None => self.shop_say("Pegang item di tangan dulu.".to_string()),
            },
            Act::AddMoney => {
                let currency = shop().currency.clone();
                if let Currency::Score(o) = currency {
                    self.shop_setup_money();
                    let holder = self.shop_holder();
                    self.score.board.add(&holder, &o, 1000);
                    self.player_menu_sound("minecraft:entity.experience_orb.pickup");
                } else {
                    self.shop_say("Mata uang toko berupa item. Pilih scoreboard money dulu.".to_string());
                }
            }
            Act::IconFromHeld(c) => match self.shop_held() {
                Some(id) => {
                    if let Some(cat) = shop().cats.get_mut(c) {
                        cat.icon = id;
                    }
                    save(&shop());
                    self.player_menu_sound("minecraft:ui.button.click");
                    self.shop_refresh();
                }
                None => self.shop_say("Pegang item di tangan dulu, lalu buka lagi .shop menu.".to_string()),
            },
            Act::AddFromHeld(c) => match self.shop_held() {
                Some(id) => {
                    let full = {
                        let mut s = shop();
                        let max = usable(&s);
                        match s.cats.get_mut(c) {
                            Some(cat) if cat.items.len() < max => {
                                cat.items.push(Entry {
                                    item: id.clone(),
                                    count: 1,
                                    price: 10,
                                });
                                false
                            }
                            _ => true,
                        }
                    };
                    if full {
                        self.shop_say("Kategori penuh.".to_string());
                    } else {
                        save(&shop());
                        self.player_menu_sound("minecraft:entity.experience_orb.pickup");
                        self.shop_refresh();
                    }
                }
                None => self.shop_say("Pegang item di tangan dulu, lalu buka lagi .shop menu.".to_string()),
            },
            Act::Count(c, k, delta) => {
                let item = shop()
                    .cats
                    .get(c)
                    .and_then(|c| c.items.get(k))
                    .map(|e| e.item.clone());
                if let Some(item) = item {
                    let id: std::sync::Arc<str> = item.as_str().into();
                    let max = self.res.items().get(&id).map_or(64, |i| i.max_stack).max(1);
                    if let Some(e) = shop().cats.get_mut(c).and_then(|c| c.items.get_mut(k)) {
                        e.count = e.count.saturating_add_signed(delta).clamp(1, max);
                    }
                    save(&shop());
                    self.player_menu_sound("minecraft:ui.button.click");
                    self.shop_refresh();
                }
            }
            Act::Ask(prompt, text) => {
                shop().prompt = Some(prompt);
                self.close_container();
                self.shop_say(text.to_string());
            }
            Act::Say(text) => self.shop_say(text.to_string()),
        }
    }

    /// The item in hand (its id), if any.
    fn shop_held(&self) -> Option<String> {
        self.inventory
            .get(self.selected)
            .and_then(|s| s.as_ref())
            .map(|s| s.item.to_string())
    }

    /// Creates the `money` objective when it is missing and shows it on the sidebar.
    fn shop_setup_money(&mut self) {
        if self.score.board.objective("money").is_none() {
            let _ = self.as_console(|g| g.run_command("scoreboard objectives add money dummy \"Money\""));
            let _ = self.as_console(|g| g.run_command("scoreboard objectives setdisplay sidebar money"));
        }
    }

    /// A chat line while a prompt is waiting: true when it was the answer.
    pub(super) fn shop_prompt(&mut self, text: &str) -> bool {
        let Some(prompt) = shop().prompt.take() else {
            return false;
        };
        let text = text.trim();
        if text.eq_ignore_ascii_case("batal") {
            self.shop_say("Dibatalkan. Ketik .shop menu untuk lanjut.".to_string());
            return true;
        }
        let mut s = shop();
        let done = match prompt {
            Prompt::NewCat | Prompt::Rename(_) => {
                let name = clean(text);
                if name.is_empty() {
                    "Nama kosong.".to_string()
                } else if s.cats.iter().any(|c| c.name.eq_ignore_ascii_case(&name)) {
                    "Nama itu sudah dipakai.".to_string()
                } else if let Prompt::Rename(c) = prompt {
                    if let Some(cat) = s.cats.get_mut(c) {
                        cat.name = name.clone();
                    }
                    s.view = View::CatSet(c);
                    s.last_admin = View::CatSet(c);
                    format!("Nama kategori sekarang {name}.")
                } else if let Some(slot) = free_slot(&s) {
                    s.cats.push(cat(&name, "minecraft:chest", slot));
                    let n = s.cats.len() - 1;
                    s.view = View::CatSet(n);
                    s.last_admin = View::CatSet(n);
                    format!("Kategori {name} dibuat di slot {}.", slot + 1)
                } else {
                    "Tidak ada slot kosong.".to_string()
                }
            }
            Prompt::Price(c, k) => match text.parse::<u32>() {
                Ok(price) => {
                    if let Some(e) = s.cats.get_mut(c).and_then(|c| c.items.get_mut(k)) {
                        e.price = price.min(1_000_000);
                    }
                    s.view = View::Item(c, k);
                    s.last_admin = View::Item(c, k);
                    format!("Harga sekarang {}.", price.min(1_000_000))
                }
                Err(_) => "Itu bukan angka.".to_string(),
            },
        };
        save(&s);
        drop(s);
        self.shop_say(format!("{done} Ketik .shop menu untuk lanjut."));
        true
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
            self.shop_say(format!("Objective '{o}' belum ada. Buka .shop menu lalu klik emas (mata uang)."));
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
        let holder = self.shop_holder();
        if self.shop_balance(c, &holder) < i64::from(price) {
            return false;
        }
        match c {
            Currency::Item(i) => self.shop_take(i, price),
            Currency::Score(o) => {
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
                let holder = self.shop_holder();
                self.score.board.add(&holder, o, price as i32);
            }
        }
    }

    /// `.shop ...` from the chat; `rest` is what follows `.shop`.
    pub(super) fn shop_command(&mut self, rest: &str) {
        match rest.trim() {
            "" => self.open_shop(View::Shop),
            "menu" => {
                let view = shop().last_admin;
                self.open_shop(view);
            }
            _ => self.shop_say("Pakai: .shop (buka toko) atau .shop menu (pengaturan).".to_string()),
        }
    }
}
