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
/// Prefix of the display names (none; display stacks carry a marker component instead).
const TAG: &str = "";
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
    /// Choose how many of a good to buy.
    Buy(usize, usize),
    /// Settings: pick an item from the player's inventory.
    Pick(PickFor),
}

/// What an item picked from the inventory is for.
#[derive(Clone, Copy, PartialEq)]
enum PickFor {
    /// A new good in a category.
    Good(usize),
    /// The icon of a category.
    Icon(usize),
    /// The item that is the money.
    Money,
}

/// A text the chat is waiting for.
#[derive(Clone, Copy)]
enum Prompt {
    NewCat,
    Rename(usize),
    Price(usize, usize),
    Title,
}

struct Shop {
    /// The name shown on the shop's main screen.
    title: String,
    /// How many of a good the amount screen buys.
    qty: u32,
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
    /// When the prompt was asked; an old one is dropped.
    prompt_at: Option<std::time::Instant>,
    /// A category or good picked up by a right click, waiting for a place to drop.
    grab: Option<(View, usize)>,
    /// The page of goods shown (28 a page).
    page: usize,
    /// The item ids of the player's inventory (hotbar first), taken when the picker opens.
    pick: Vec<Option<String>>,
    /// A delete button waiting for its second click.
    arm: Option<(View, usize)>,
    loaded: bool,
}

static SHOP: Mutex<Shop> = Mutex::new(Shop {
    title: String::new(),
    qty: 1,
    currency: Currency::Score(String::new()),
    size: 36,
    cats: Vec::new(),
    view: View::Shop,
    last_admin: View::Home,
    holder: String::new(),
    prompt: None,
    prompt_at: None,
    grab: None,
    page: 0,
    pick: Vec::new(),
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

/// Rows of the chest for the current view: goods always use the large chest.
fn vsize(s: &Shop) -> usize {
    match s.view {
        View::Cat(_) | View::Items(_) | View::Buy(..) | View::Pick(_) => 54,
        _ => s.size,
    }
}

/// Main-screen slots taken by the info book and the close button.
fn reserved(s: &Shop, i: usize) -> bool {
    i == 4 || i == s.size - 5
}


/// The chest slot of the n-th good.
fn item_slot(n: usize) -> usize {
    (1 + n / 7) * 9 + 1 + n % 7
}

/// The good that sits on a chest slot.
fn slot_item(slot: usize) -> Option<usize> {
    let (r, c) = (slot / 9, slot % 9);
    ((1..=4).contains(&r) && (1..=7).contains(&c)).then(|| (r - 1) * 7 + c - 1)
}

/// A free main-screen slot, the middle row first.
fn free_slot(s: &Shop) -> Option<usize> {
    let max = usable(s);
    [10, 12, 14, 16, 11, 13, 15, 9, 17]
        .into_iter()
        .chain(0..max)
        .find(|i| *i < max && !reserved(s, *i) && !s.cats.iter().any(|c| c.slot == *i))
}

/// Puts every category on a slot of its own inside the chest.
fn normalize(s: &mut Shop) {
    let max = usable(s);
    for i in 0..s.cats.len() {
        let slot = s.cats[i].slot;
        let taken = s.cats[..i].iter().any(|c| c.slot == slot);
        if slot >= max || reserved(s, slot) || taken {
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
        s.title = "Toko".to_string();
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
                } else if let Some(t) = line.strip_prefix("title=") {
                    let t = clean(t);
                    if !t.is_empty() {
                        s.title = t;
                    }
                } else if let Some(n) = line.strip_prefix("size=") {
                    // The main screen is always the 4-row chest; the old setting is ignored.
                    let _ = n;
                    s.size = 36;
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
        s.size = 36;
        normalize(&mut s);
    }
    s
}

fn save(s: &Shop) {
    let cur = match &s.currency {
        Currency::Item(i) => format!("item:{i}"),
        Currency::Score(o) => format!("score:{o}"),
    };
    let mut text = format!("currency={cur}\nsize={}\ntitle={}\n", s.size, s.title);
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

/// A text component: plain text, not italic, with an optional colour.
fn text_tag(text: &str, color: Option<&str>) -> Tag {
    let mut parts = vec![
        ("text", Tag::String(text.into())),
        ("italic", Tag::Byte(0)),
    ];
    if let Some(c) = color {
        parts.push(("color", Tag::String(c.into())));
    }
    Tag::compound(parts)
}

/// Marks a stack as a shop display stack.
fn mark(stack: &mut ItemStack) {
    stack.data_mut().set_other(
        "minecraft:custom_data",
        Some(Tag::compound([("starling_shop", Tag::Byte(1))])),
    );
}

/// Description lines under a name: (text, colour).
fn set_lore(stack: &mut ItemStack, lines: &[(String, &str)]) {
    let list = lines.iter().map(|(t, c)| text_tag(t, Some(c))).collect();
    stack
        .data_mut()
        .set_other("minecraft:lore", Some(Tag::List(list)));
}

fn named(item: &str, count: u32, name: String) -> ItemStack {
    let mut stack = ItemStack::new(item, count);
    stack.data_mut().custom_name = Some(text_tag(&name, Some("yellow")));
    mark(&mut stack);
    stack
}

fn is_display(stack: &ItemStack) -> bool {
    stack
        .data()
        .and_then(|d| d.other("minecraft:custom_data"))
        .is_some_and(|t| t.get("starling_shop").is_some())
}

fn cur_name(c: &Currency) -> &str {
    match c {
        Currency::Item(i) => short(i),
        Currency::Score(o) => o,
    }
}

/// A button with a name and description lines.
fn button_l(slots: &mut [Option<ItemStack>], at: usize, item: &str, name: &str, lore: &[(String, &str)]) {
    if let Some(slot) = slots.get_mut(at) {
        let mut stack = named(item, 1, name.to_string());
        set_lore(&mut stack, lore);
        *slot = Some(stack);
    }
}

/// The page arrows of a list of goods (slots 48 and 50 of the large chest).
fn nav(slots: &mut [Option<ItemStack>], s: &Shop, total: usize) {
    if s.page > 0 {
        let lore = [("Klik untuk ke halaman sebelumnya.".to_string(), "gray")];
        button_l(slots, 48, "minecraft:arrow", "Halaman sebelumnya", &lore);
    }
    if (s.page + 1) * 28 < total {
        let lore = [("Klik untuk ke halaman berikutnya.".to_string(), "gray")];
        button_l(slots, 50, "minecraft:arrow", "Halaman berikutnya", &lore);
    }
}

/// A good as the shop shows it: the item's own name, with the price underneath.
fn good_stack(e: &Entry, c: &Currency) -> ItemStack {
    let mut stack = ItemStack::new(&e.item, e.count);
    mark(&mut stack);
    set_lore(
        &mut stack,
        &[
            (format!("Harga: {} {}", e.price, cur_name(c)), "yellow"),
            (format!("Jumlah: {}", e.count), "gray"),
            (String::new(), "gray"),
            ("-> Klik untuk beli".to_string(), "green"),
        ],
    );
    stack
}

/// A button: an item with a name.
fn button(slots: &mut [Option<ItemStack>], at: usize, item: &str, name: String) {
    if let Some(slot) = slots.get_mut(at) {
        *slot = Some(named(item, 1, format!("{TAG}{name}")));
    }
}

/// What the chest shows for the current view.
fn build(s: &Shop) -> Vec<Option<ItemStack>> {
    let size = vsize(s);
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
                button_l(
                    &mut slots,
                    c.slot,
                    &c.icon,
                    &c.name,
                    &[
                        ("Item interaktif".to_string(), "gray"),
                        (String::new(), "gray"),
                        (format!("{} barang di kategori ini", c.items.len()), "gray"),
                        (String::new(), "gray"),
                        ("-> Klik untuk lihat".to_string(), "green"),
                    ],
                );
            }
            button_l(
                &mut slots,
                4,
                "minecraft:book",
                &s.title,
                &[
                    ("Informasi".to_string(), "gray"),
                    (String::new(), "gray"),
                    ("Pilih kategori untuk melihat barang.".to_string(), "gray"),
                    (format!("Semua dibeli dengan {}.", cur_name(&s.currency)), "gray"),
                ],
            );
            button_l(
                &mut slots,
                size - 5,
                "minecraft:barrier",
                "Tutup",
                &[("Klik untuk menutup toko.".to_string(), "gray")],
            );
        }
        View::Cat(c) => {
            if let Some(c) = s.cats.get(c) {
                for (n, e) in c.items.iter().enumerate().skip(s.page * 28).take(28) {
                    slots[item_slot(n - s.page * 28)] = Some(good_stack(e, &s.currency));
                }
                nav(&mut slots, s, c.items.len());
            }
            button_l(
                &mut slots,
                size - 5,
                "minecraft:compass",
                "Menu utama",
                &[("Klik untuk kembali ke menu utama.".to_string(), "gray")],
            );
        }
        View::Pick(_) => {
            for k in 0..36 {
                // The chest shows the inventory as the game does: the main rows, then the hotbar.
                let inv = if k < 27 { 9 + k } else { k - 27 };
                if let Some(Some(id)) = s.pick.get(inv) {
                    let mut stack = ItemStack::new(id, 1);
                    mark(&mut stack);
                    set_lore(&mut stack, &[("-> Klik untuk memilih".to_string(), "green")]);
                    slots[k] = Some(stack);
                }
            }
            button_l(
                &mut slots,
                49,
                "minecraft:book",
                "Pilih barang",
                &[("Klik barang di inventorimu untuk memilihnya.".to_string(), "gray")],
            );
            button(&mut slots, back, "minecraft:arrow", "Kembali".to_string());
        }
        View::Buy(c, k) => {
            if let Some(e) = s.cats.get(c).and_then(|c| c.items.get(k)) {
                let total = e.count * s.qty;
                let mut shown = named(
                    &e.item,
                    total.min(64),
                    format!("{TAG}{} x{total} | Total: {} {}", short(&e.item), e.price * s.qty, cur_name(&s.currency)),
                );
                shown.count = total.min(64);
                slots[4] = Some(shown);
                for (at, n) in [(10, 64), (11, 8), (12, 1)] {
                    button(&mut slots, at, "minecraft:red_stained_glass_pane", format!("-{n}"));
                }
                for (at, n) in [(14, 1), (15, 8), (16, 64)] {
                    button(&mut slots, at, "minecraft:lime_stained_glass_pane", format!("+{n}"));
                }
                button(
                    &mut slots,
                    size - 5,
                    "minecraft:emerald_block",
                    format!(
                        "Beli {total}x {} - {} {}",
                        short(&e.item),
                        e.price * s.qty,
                        cur_name(&s.currency)
                    ),
                );
            }
            button(&mut slots, back, "minecraft:arrow", "Kembali".to_string());
        }
        View::Home => {
            button(&mut slots, 10, "minecraft:chest", "Atur kategori".to_string());
            button(
                &mut slots,
                11,
                "minecraft:name_tag",
                format!("Judul toko: {} - klik untuk ganti", s.title),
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
                "Klik: pilih item dari inventori sebagai uang".to_string(),
            );
            button(&mut slots, 16, "minecraft:gold_block", "Tambah uang +1000".to_string());
            button(&mut slots, 22, "minecraft:emerald_block", "Buka toko".to_string());
        }
        View::Cats => {
            for (i, c) in s.cats.iter().enumerate() {
                let name = if s.grab == Some((View::Cats, i)) {
                    format!("[DIPEGANG] {} - klik slot tujuan", c.name)
                } else {
                    format!("{} - klik: atur, klik kanan: pindah", c.name)
                };
                button(&mut slots, c.slot, &c.icon, name);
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
                    "Ganti ikon: klik lalu pilih dari inventori".to_string(),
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
                    None if reserved(s, i) => button(
                        &mut slots,
                        i,
                        "minecraft:gray_stained_glass_pane",
                        "Dipakai tombol toko".to_string(),
                    ),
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
                for (i, e) in c.items.iter().enumerate().skip(s.page * 28).take(28) {
                    let name = if s.grab == Some((s.view, i)) {
                        format!("[DIPEGANG] {} - klik tempat tujuan", good(e))
                    } else {
                        format!("{} - klik: atur, klik kanan: pindah", good(e))
                    };
                    button(&mut slots, item_slot(i - s.page * 28), &e.item, name);
                }
                nav(&mut slots, s, c.items.len());
            }
            button(
                &mut slots,
                extra,
                "minecraft:nether_star",
                "Tambah barang: klik lalu pilih dari inventori".to_string(),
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
    // The shop screens have no empty slots: black glass panes with a blank name fill them.
    if matches!(s.view, View::Shop | View::Cat(_) | View::Buy(..) | View::Pick(_)) {
        for slot in slots.iter_mut().filter(|s| s.is_none()) {
            let mut pane = ItemStack::new("minecraft:black_stained_glass_pane", 1);
            pane.data_mut().custom_name = Some(text_tag(" ", None));
            mark(&mut pane);
            *slot = Some(pane);
        }
    }
    slots
}

/// What a click asks of the game itself (the state was changed under the lock).
enum Act {
    None,
    Refresh,
    BuyQty(usize, usize, u32),
    Close,
    CurrencyMoney,
    OpenPick(PickFor),
    Picked(PickFor, String),
    AddMoney,
    Count(usize, usize, i32),
    Ask(Prompt, &'static str),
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
        vsize(&shop()) / 9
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
            View::Shop => format!("{} | {money}", s.title),
            View::Cat(c) => format!("{} | {money}", name(c)),
            View::Home => "Pengaturan toko".to_string(),
            View::Cats => "Pengaturan > Kategori".to_string(),
            View::CatSet(c) => format!("Atur: {}", name(c)),
            View::Slots(c) => format!("Pilih slot: {}", name(c)),
            View::Items(c) => format!("Barang: {}", name(c)),
            View::Item(..) => "Atur barang".to_string(),
            View::Buy(..) => "Pilih jumlah".to_string(),
            View::Pick(_) => "Pilih barang dari inventori".to_string(),
        }
    }

    fn shop_refresh(&mut self) {
        {
            // A page past the last one (after a delete) goes back to the last.
            let mut s = shop();
            if let View::Cat(c) | View::Items(c) = s.view {
                let n = s.cats.get(c).map_or(0, |c| c.items.len());
                s.page = s.page.min(n.saturating_sub(1) / 28);
            }
        }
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
            s.grab = None;
            s.page = 0;
            if !matches!(view, View::Shop | View::Cat(_) | View::Buy(..)) {
                s.last_admin = view;
            }
        }
        self.shop_refresh();
        self.container = Some(SHOP_KEY);
        self.set_screen(Screen::Inventory);
        self.capture(false);
        self.right = false;
    }

    /// Closes the shop and goes back to the game (not to the inventory screen).
    fn shop_leave(&mut self) {
        self.close_container();
        self.set_screen(Screen::Playing);
        self.capture(true);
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
            let size = vsize(&s);
            let (back, extra, max) = (size - 1, size - 2, usable(&s));
            let view = s.view;
            let armed = s.arm.take() == Some((view, index));
            if index == back || index == extra {
                s.grab = None;
            }
            let mut act = Act::None;
            match view {
                View::Shop => {
                    if index == size - 5 {
                        act = Act::Close;
                    } else if let Some(c) = cat_at(&s, index) {
                        s.view = View::Cat(c);
                        s.page = 0;
                        act = Act::Refresh;
                    }
                }
                View::Cat(c) => {
                    let len = s.cats.get(c).map_or(0, |c| c.items.len());
                    if index == size - 5 {
                        s.view = View::Shop;
                        act = Act::Refresh;
                    } else if index == 48 && s.page > 0 {
                        s.page -= 1;
                        act = Act::Refresh;
                    } else if index == 50 && (s.page + 1) * 28 < len {
                        s.page += 1;
                        act = Act::Refresh;
                    } else if let Some(i) = slot_item(index)
                        .map(|i| i + s.page * 28)
                        .filter(|i| *i < len)
                    {
                        s.qty = 1;
                        s.view = View::Buy(c, i);
                        act = Act::Refresh;
                    }
                }
                View::Pick(f) => {
                    if index == back {
                        s.view = match f {
                            PickFor::Good(c) => View::Items(c),
                            PickFor::Icon(c) => View::CatSet(c),
                            PickFor::Money => View::Home,
                        };
                        act = Act::Refresh;
                    } else if index < 36 {
                        let inv = if index < 27 { 9 + index } else { index - 27 };
                        if let Some(Some(id)) = s.pick.get(inv).cloned() {
                            act = Act::Picked(f, id);
                        }
                    }
                }
                View::Buy(c, k) => match index {
                    _ if index == back => {
                        s.view = View::Cat(c);
                        act = Act::Refresh;
                    }
                    _ if index == size - 5 => act = Act::BuyQty(c, k, s.qty),
                    _ => {
                        let d: i32 = match index {
                            10 => -64,
                            11 => -8,
                            12 => -1,
                            14 => 1,
                            15 => 8,
                            16 => 64,
                            _ => 0,
                        };
                        if d != 0 {
                            s.qty = (s.qty as i32 + d).clamp(1, 64) as u32;
                            act = Act::Refresh;
                        }
                    }
                },
                View::Home => {
                    act = match index {
                        10 => {
                            s.view = View::Cats;
                            Act::Refresh
                        }
                        11 => Act::Ask(Prompt::Title, "Ketik judul toko baru di chat (ketik batal untuk membatalkan)."),
                        14 => Act::CurrencyMoney,
                        15 => Act::OpenPick(PickFor::Money),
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
                    } else {
                        let held = s.grab.filter(|g| g.0 == view).map(|g| g.1);
                        let n = s.cats.len();
                        match (held, cat_at(&s, index)) {
                            (Some(g), Some(t)) if g != t && g < n => {
                                let (a, b) = (s.cats[g].slot, s.cats[t].slot);
                                s.cats[g].slot = b;
                                s.cats[t].slot = a;
                                s.grab = None;
                                save(&s);
                                act = Act::Refresh;
                            }
                            (Some(g), None) if g < n && index < max && !reserved(&s, index) => {
                                s.cats[g].slot = index;
                                s.grab = None;
                                save(&s);
                                act = Act::Refresh;
                            }
                            (Some(_), _) => {
                                s.grab = None;
                                act = Act::Refresh;
                            }
                            (None, Some(t)) if right => {
                                s.grab = Some((view, t));
                                act = Act::Refresh;
                            }
                            (None, Some(t)) => {
                                s.view = View::CatSet(t);
                                act = Act::Refresh;
                            }
                            _ => {}
                        }
                    }
                }
                View::CatSet(c) => match index {
                    _ if index == back => {
                        s.view = View::Cats;
                        act = Act::Refresh;
                    }
                    10 => act = Act::OpenPick(PickFor::Icon(c)),
                    12 => {
                        act = Act::Ask(Prompt::Rename(c), "Ketik nama baru kategori di chat (ketik batal untuk membatalkan).");
                    }
                    14 => {
                        s.view = View::Slots(c);
                        act = Act::Refresh;
                    }
                    16 => {
                        s.view = View::Items(c);
                        s.page = 0;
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
                    } else if index < max
                        && !reserved(&s, index)
                        && cat_at(&s, index).is_none()
                        && c < s.cats.len()
                    {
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
                        act = Act::OpenPick(PickFor::Good(c));
                    } else if index == 48 && s.page > 0 {
                        s.page -= 1;
                        act = Act::Refresh;
                    } else if index == 50
                        && (s.page + 1) * 28 < s.cats.get(c).map_or(0, |c| c.items.len())
                    {
                        s.page += 1;
                        act = Act::Refresh;
                    } else if let Some(i) = slot_item(index).map(|i| i + s.page * 28) {
                        let len = s.cats.get(c).map_or(0, |c| c.items.len());
                        let held = s.grab.filter(|g| g.0 == view).map(|g| g.1);
                        match held {
                            Some(g) if g < len => {
                                let to = i.min(len - 1);
                                if let Some(cat) = s.cats.get_mut(c) {
                                    let e = cat.items.remove(g);
                                    cat.items.insert(to, e);
                                }
                                s.grab = None;
                                save(&s);
                                act = Act::Refresh;
                            }
                            Some(_) => {
                                s.grab = None;
                                act = Act::Refresh;
                            }
                            None if i < len && right => {
                                s.grab = Some((view, i));
                                act = Act::Refresh;
                            }
                            None if i < len => {
                                s.view = View::Item(c, i);
                                act = Act::Refresh;
                            }
                            None => {}
                        }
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
            Act::BuyQty(c, k, q) => self.shop_buy(c, k, q),
            Act::Close => self.shop_leave(),
            Act::CurrencyMoney => {
                self.shop_setup_money();
                shop().currency = Currency::Score("money".to_string());
                save(&shop());
                self.shop_holder();
                self.shop_say("Mata uang toko: scoreboard money.".to_string());
                self.shop_refresh();
            }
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
            Act::OpenPick(f) => {
                let ids = self
                    .inventory
                    .iter()
                    .take(36)
                    .map(|s| s.as_ref().filter(|s| !is_display(s)).map(|s| s.item.to_string()))
                    .collect();
                {
                    let mut s = shop();
                    s.pick = ids;
                    s.view = View::Pick(f);
                    s.arm = None;
                    s.grab = None;
                }
                self.player_menu_sound("minecraft:ui.button.click");
                self.shop_refresh();
            }
            Act::Picked(f, id) => match f {
                PickFor::Good(c) => {
                    {
                        let mut s = shop();
                        if let Some(cat) = s.cats.get_mut(c) {
                            cat.items.push(Entry {
                                item: id.clone(),
                                count: 1,
                                price: 10,
                            });
                            let last = (cat.items.len() - 1) / 28;
                            s.page = last;
                        }
                    }
                    save(&shop());
                    self.player_menu_sound("minecraft:entity.experience_orb.pickup");
                    self.shop_say(format!("Ditambah: {} (harga 10). Klik Kembali kalau sudah selesai.", short(&id)));
                }
                PickFor::Icon(c) => {
                    {
                        let mut s = shop();
                        if let Some(cat) = s.cats.get_mut(c) {
                            cat.icon = id;
                        }
                        s.view = View::CatSet(c);
                    }
                    save(&shop());
                    self.player_menu_sound("minecraft:ui.button.click");
                    self.shop_refresh();
                }
                PickFor::Money => {
                    {
                        let mut s = shop();
                        s.currency = Currency::Item(id.clone());
                        s.view = View::Home;
                    }
                    save(&shop());
                    self.shop_say(format!("Mata uang toko: item {}.", short(&id)));
                    self.shop_refresh();
                }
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
                {
                    let mut s = shop();
                    s.prompt = Some(prompt);
                    s.prompt_at = Some(std::time::Instant::now());
                }
                self.shop_leave();
                self.shop_say(text.to_string());
                // The chat box opens by itself; the shop comes back once it is sent.
                self.begin_chat_screen("", false);
            }
        }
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
        let prompt = {
            let mut s = shop();
            let fresh = s
                .prompt_at
                .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(180));
            match s.prompt.take() {
                Some(p) if fresh => p,
                _ => return false,
            }
        };
        let text = text.trim();
        if text.eq_ignore_ascii_case("batal") {
            let view = shop().view;
            self.shop_say("Dibatalkan.".to_string());
            self.open_shop(view);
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
            Prompt::Title => {
                let t = clean(text);
                if t.is_empty() {
                    "Judul kosong.".to_string()
                } else {
                    s.title = t.clone();
                    s.view = View::Home;
                    s.last_admin = View::Home;
                    format!("Judul toko sekarang {t}.")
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
        let view = s.view;
        drop(s);
        self.shop_say(done);
        self.open_shop(view);
        true
    }

    fn shop_buy(&mut self, cat_index: usize, index: usize, qty: u32) {
        let (entry, currency) = {
            let s = shop();
            let Some(e) = s.cats.get(cat_index).and_then(|c| c.items.get(index)) else {
                return;
            };
            (e.clone(), s.currency.clone())
        };
        let price = entry.price.saturating_mul(qty);
        let total = entry.count * qty;
        if let Currency::Score(o) = &currency
            && self.score.board.objective(o).is_none()
        {
            self.shop_say(format!("Objective '{o}' belum ada. Buka .shop menu lalu klik emas (mata uang)."));
            return;
        }
        if !self.shop_pay(&currency, price) {
            self.player_menu_sound("minecraft:entity.villager.no");
            self.shop_say(format!("Uang tidak cukup: butuh {price} {}.", cur_name(&currency)));
            return;
        }
        let id: std::sync::Arc<str> = entry.item.as_str().into();
        let max = self.res.items().get(&id).map_or(64, |i| i.max_stack).max(1);
        let (mut given, mut left, mut full) = (0, total, false);
        while left > 0 {
            let chunk = left.min(max);
            match self.add_stack_to_inventory(ItemStack::new(&entry.item, chunk)) {
                Some(rest) => {
                    given += chunk - rest.count;
                    full = true;
                    break;
                }
                None => {
                    given += chunk;
                    left -= chunk;
                }
            }
        }
        if full {
            // No room for all of it: take back what went in and return the money.
            self.shop_take(&entry.item, given);
            self.shop_refund(&currency, price);
            self.player_menu_sound("minecraft:entity.villager.no");
            self.shop_say("Inventori penuh.".to_string());
            return;
        }
        self.player_menu_sound("minecraft:entity.experience_orb.pickup");
        self.shop_say(format!(
            "Dibeli: {total}x {} (-{price} {})",
            short(&entry.item),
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
                let view = {
                    let mut s = shop();
                    s.prompt = None;
                    s.last_admin
                };
                self.open_shop(view);
            }
            _ => self.shop_say("Pakai: .shop (buka toko) atau .shop menu (pengaturan).".to_string()),
        }
    }
}
