//! A building guide: a `.litematic` shown in the world as translucent boxes where blocks are
//! still missing, switched with `.sch` in chat. It only draws; every block is placed by hand.
use super::*;
use horizon_core::nbt::{Limits, Tag};
use mod_api::{WorldDepth, WorldLine, WorldQuad};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Blocks within this many blocks of the player are checked, and at most `MAX_BOXES` nearest
/// of the missing ones drawn, so a huge schematic stays light.
const RADIUS: i32 = 14;
const MAX_BOXES: usize = 300;
/// Cells a schematic may hold (a 32-bit phone has little memory).
const MAX_CELLS: usize = 64_000_000;

struct Region {
    /// The region's smallest corner, relative to the schematic's origin.
    offset: [i32; 3],
    size: [i32; 3],
    palette: Vec<String>,
    air: Vec<bool>,
    /// One palette index per cell, x fastest, then z, then y.
    cells: Vec<u16>,
}

struct Schematic {
    name: String,
    regions: Vec<Region>,
    origin: [i32; 3],
    layer: Option<i32>,
    shown: bool,
}

static SCHEMATIC: Mutex<Option<Schematic>> = Mutex::new(None);
/// How many boxes the last frame drew (for `.sch info`).
static DRAWN: AtomicUsize = AtomicUsize::new(0);

/// The schematic's size over all its regions.
fn extent(s: &Schematic) -> [i32; 3] {
    s.regions.iter().fold([0; 3], |m, r| {
        std::array::from_fn(|a| m[a].max(r.offset[a] + r.size[a]))
    })
}

fn schematics_dir() -> std::path::PathBuf {
    let android = std::path::PathBuf::from("/storage/emulated/0/StarlingPreview");
    if android.is_dir() {
        android.join("schematics")
    } else {
        std::path::PathBuf::from("schematics")
    }
}

fn int_of(tag: &Tag, key: &str) -> Option<i32> {
    match tag.get(key) {
        Some(Tag::Int(v)) => Some(*v),
        _ => None,
    }
}

fn triple(tag: &Tag) -> Option<[i32; 3]> {
    Some([int_of(tag, "x")?, int_of(tag, "y")?, int_of(tag, "z")?])
}

fn load_litematic(path: &std::path::Path) -> std::result::Result<Schematic, String> {
    use std::io::Read;
    let packed = std::fs::read(path).map_err(|e| format!("file tidak bisa dibuka: {e}"))?;
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(&packed[..])
        .read_to_end(&mut bytes)
        .map_err(|e| format!("bukan file litematic (gzip gagal): {e}"))?;
    drop(packed);
    let (named, _) = horizon_core::nbt::read_named(&bytes, Limits::templates())
        .map_err(|e| format!("isi file rusak: {e:?}"))?;
    drop(bytes);
    let Some(Tag::Compound(regions)) = named.tag.get("Regions") else {
        return Err("bukan file litematic (tidak ada Regions)".to_string());
    };
    let mut out = Vec::new();
    let mut total = 0usize;
    for (_, region) in regions.iter() {
        let (Some(pos), Some(size)) = (
            region.get("Position").and_then(triple),
            region.get("Size").and_then(triple),
        ) else {
            continue;
        };
        let Some(Tag::List(entries)) = region.get("BlockStatePalette") else {
            continue;
        };
        let Some(Tag::LongArray(longs)) = region.get("BlockStates") else {
            continue;
        };
        let palette: Vec<String> = entries
            .iter()
            .map(|e| match e.get("Name") {
                Some(Tag::String(name)) => name.to_string_lossy(),
                _ => "minecraft:air".to_string(),
            })
            .collect();
        if palette.is_empty() || palette.len() > u16::MAX as usize {
            continue;
        }
        let dims = size.map(|s| s.unsigned_abs() as usize);
        let count = dims[0].saturating_mul(dims[1]).saturating_mul(dims[2]);
        total = total.saturating_add(count);
        if count == 0 || total > MAX_CELLS {
            return Err(format!("bangunan terlalu besar untuk HP ini ({total} sel)"));
        }
        let bits = (usize::BITS - (palette.len() - 1).leading_zeros()).max(2) as usize;
        let mask = (1u64 << bits) - 1;
        let words: Vec<u64> = longs.iter().map(|&v| v as u64).collect();
        let mut cells = Vec::with_capacity(count);
        for i in 0..count {
            let start = i * bits;
            let (word, shift) = (start >> 6, start & 63);
            let Some(&low) = words.get(word) else {
                cells.push(0);
                continue;
            };
            let mut value = low >> shift;
            if shift + bits > 64 {
                if let Some(&high) = words.get(word + 1) {
                    value |= high << (64 - shift);
                }
            }
            cells.push(((value & mask) as usize).min(palette.len() - 1) as u16);
        }
        // A negative size runs backwards from its position.
        let offset: [i32; 3] = std::array::from_fn(|a| pos[a] + if size[a] < 0 { size[a] + 1 } else { 0 });
        let air: Vec<bool> = palette
            .iter()
            .map(|n| matches!(n.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"))
            .collect();
        out.push(Region {
            offset,
            size: dims.map(|d| d as i32),
            palette,
            air,
            cells,
        });
    }
    if out.is_empty() {
        return Err("tidak ada wilayah yang bisa dibaca di file itu".to_string());
    }
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Schematic {
        name,
        regions: out,
        origin: [0; 3],
        layer: None,
        shown: true,
    })
}

/// The 12 edges and 6 faces of the box `min..max`.
fn box_geometry(min: [f64; 3], max: [f64; 3], line: u32, fill: u32) -> (Vec<WorldLine>, Vec<WorldQuad>) {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let c = |x: f64, y: f64, z: f64| [x, y, z];
    let edges = [
        (c(x0, y0, z0), c(x1, y0, z0)),
        (c(x0, y0, z1), c(x1, y0, z1)),
        (c(x0, y1, z0), c(x1, y1, z0)),
        (c(x0, y1, z1), c(x1, y1, z1)),
        (c(x0, y0, z0), c(x0, y0, z1)),
        (c(x1, y0, z0), c(x1, y0, z1)),
        (c(x0, y1, z0), c(x0, y1, z1)),
        (c(x1, y1, z0), c(x1, y1, z1)),
        (c(x0, y0, z0), c(x0, y1, z0)),
        (c(x1, y0, z0), c(x1, y1, z0)),
        (c(x0, y0, z1), c(x0, y1, z1)),
        (c(x1, y0, z1), c(x1, y1, z1)),
    ];
    let faces = [
        [c(x0, y1, z0), c(x0, y0, z0), c(x0, y0, z1), c(x0, y1, z1)],
        [c(x1, y1, z0), c(x1, y0, z0), c(x1, y0, z1), c(x1, y1, z1)],
        [c(x0, y0, z0), c(x1, y0, z0), c(x1, y0, z1), c(x0, y0, z1)],
        [c(x0, y1, z0), c(x1, y1, z0), c(x1, y1, z1), c(x0, y1, z1)],
        [c(x0, y1, z0), c(x0, y0, z0), c(x1, y0, z0), c(x1, y1, z0)],
        [c(x0, y1, z1), c(x0, y0, z1), c(x1, y0, z1), c(x1, y1, z1)],
    ];
    (
        edges
            .iter()
            .map(|&(a, b)| WorldLine::new(a, b, line, 2.0, WorldDepth::Tested))
            .collect(),
        faces
            .iter()
            .map(|&q| WorldQuad::new(q, fill, WorldDepth::Tested))
            .collect(),
    )
}

/// A missing block's colour, by its palette entry, as RGB.
const KINDS: [u32; 8] = [
    0x4FC3F7, 0x81C784, 0xFFB74D, 0xBA68C8, 0xF06292, 0xFFF176, 0x4DB6AC, 0xA1887F,
];

impl Game<'_> {
    /// `.sch ...` in chat: load, place, move and filter the building guide.
    pub(crate) fn schematic_command(&mut self, args: &str) {
        let say = |g: &mut Self, text: String| {
            g.system_message(crate::text::Text::literal(format!("[sch] {text}")));
        };
        let feet = self.player.as_ref().map(|p| {
            [
                p.position.x.floor() as i32,
                p.position.y.floor() as i32,
                p.position.z.floor() as i32,
            ]
        });
        let mut words = args.split_whitespace();
        let command = words.next().unwrap_or("help");
        let rest: Vec<&str> = words.collect();
        let mut slot = SCHEMATIC.lock().unwrap_or_else(|e| e.into_inner());
        match command {
            "list" => {
                let dir = schematics_dir();
                let _ = std::fs::create_dir_all(&dir);
                let mut names: Vec<String> = std::fs::read_dir(&dir)
                    .map(|rd| {
                        rd.filter_map(|e| e.ok())
                            .filter_map(|e| e.file_name().into_string().ok())
                            .filter(|n| n.ends_with(".litematic"))
                            .collect()
                    })
                    .unwrap_or_default();
                names.sort();
                drop(slot);
                if names.is_empty() {
                    say(self, format!("tidak ada file .litematic di {}", dir.display()));
                } else {
                    say(self, format!("file: {}", names.join(", ")));
                }
            }
            "load" => {
                let Some(name) = rest.first() else {
                    drop(slot);
                    say(self, "pakai: .sch load namafile".to_string());
                    return;
                };
                let dir = schematics_dir();
                let _ = std::fs::create_dir_all(&dir);
                let mut path = dir.join(name);
                if !path.is_file() {
                    path = dir.join(format!("{name}.litematic"));
                }
                match load_litematic(&path) {
                    Ok(mut s) => {
                        s.origin = feet.unwrap_or([0; 3]);
                        let size = s
                            .regions
                            .iter()
                            .fold([0; 3], |m, r| std::array::from_fn(|a| m[a].max(r.offset[a] + r.size[a])));
                        let msg = format!(
                            "dimuat {} (ukuran {}x{}x{}). Berdiri di sudut tempat bangunan, lalu .sch here",
                            s.name, size[0], size[1], size[2]
                        );
                        *slot = Some(s);
                        drop(slot);
                        say(self, msg);
                    }
                    Err(why) => {
                        drop(slot);
                        say(self, format!("gagal memuat: {why} ({})", path.display()));
                    }
                }
            }
            _ => {
                let reply = match slot.as_mut() {
                    None => "belum ada bangunan: .sch list lalu .sch load namafile".to_string(),
                    Some(s) => match command {
                        "here" => match feet {
                            Some(f) => {
                                s.origin = f;
                                format!("sudut bangunan di {} {} {}", f[0], f[1], f[2])
                            }
                            None => "posisi pemain belum ada".to_string(),
                        },
                        "move" => {
                            let d: Vec<i32> = rest.iter().filter_map(|w| w.parse().ok()).collect();
                            if d.len() == 3 {
                                for a in 0..3 {
                                    s.origin[a] += d[a];
                                }
                                format!("sudut sekarang {} {} {}", s.origin[0], s.origin[1], s.origin[2])
                            } else {
                                "pakai: .sch move dx dy dz".to_string()
                            }
                        }
                        "middle" => match feet {
                            Some(f) => {
                                let e = extent(s);
                                s.origin = [f[0] - e[0] / 2, f[1], f[2] - e[2] / 2];
                                format!(
                                    "sudut bangunan di {} {} {}; kamu di tengah lantai bawahnya",
                                    s.origin[0], s.origin[1], s.origin[2]
                                )
                            }
                            None => "posisi pemain belum ada".to_string(),
                        },
                        "find" => match feet {
                            None => "posisi pemain belum ada".to_string(),
                            Some(f) => {
                                let mut best: Option<(i64, [i32; 3])> = None;
                                for region in &s.regions {
                                    let base: [i32; 3] =
                                        std::array::from_fn(|a| s.origin[a] + region.offset[a]);
                                    let (sx, sz) = (region.size[0] as usize, region.size[2] as usize);
                                    for (i, &entry) in region.cells.iter().enumerate() {
                                        if region.air[entry as usize] {
                                            continue;
                                        }
                                        let d = [
                                            base[0] + (i % sx) as i32 - f[0],
                                            base[1] + (i / (sx * sz)) as i32 - f[1],
                                            base[2] + ((i / sx) % sz) as i32 - f[2],
                                        ];
                                        let q: i64 = d.iter().map(|&v| i64::from(v) * i64::from(v)).sum();
                                        if best.map_or(true, |b| q < b.0) {
                                            best = Some((q, d));
                                        }
                                    }
                                }
                                match best {
                                    Some((q, d)) => format!(
                                        "block terdekat: x {:+} y {:+} z {:+} dari kamu, jarak {} (x+ timur, z+ selatan, y+ atas)",
                                        d[0],
                                        d[1],
                                        d[2],
                                        (q as f64).sqrt().round() as i64
                                    ),
                                    None => "bangunan ini kosong".to_string(),
                                }
                            }
                        },
                        "on" => {
                            s.shown = true;
                            "hologram menyala".to_string()
                        }
                        "off" => {
                            s.shown = false;
                            "hologram mati".to_string()
                        }
                        "layer" => match rest.first().copied() {
                            Some("all") => {
                                s.layer = None;
                                "semua lapisan".to_string()
                            }
                            Some(n) => match n.parse::<i32>() {
                                Ok(n) => {
                                    s.layer = Some(n);
                                    format!("lapisan {n}")
                                }
                                Err(_) => "pakai: .sch layer 5 atau .sch layer all".to_string(),
                            },
                            None => "pakai: .sch layer 5 atau .sch layer all".to_string(),
                        },
                        "up" | "down" => {
                            let step = if command == "up" { 1 } else { -1 };
                            let now = s.layer.map_or(0, |l| l + step);
                            s.layer = Some(now);
                            format!("lapisan {now}")
                        }
                        "info" => format!(
                            "{} di {} {} {}, lapisan {}, {}, kotak digambar {}",
                            s.name,
                            s.origin[0],
                            s.origin[1],
                            s.origin[2],
                            s.layer.map_or("semua".to_string(), |l| l.to_string()),
                            if s.shown { "menyala" } else { "mati" },
                            DRAWN.load(Ordering::Relaxed)
                        ),
                        _ => "perintah: list, load nama, here, middle, find, move dx dy dz, layer n|all, up, down, on, off, info"
                            .to_string(),
                    },
                };
                drop(slot);
                say(self, reply);
            }
        }
    }

    /// The nearest missing blocks of the loaded schematic, as boxes: coloured by block where
    /// the cell is empty, red where another block stands.
    pub(crate) fn draw_schematic(&self, draw: &mut horizon_client::world_geometry::WorldGeometry) {
        let guard = SCHEMATIC.lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = guard.as_ref().filter(|s| s.shown) else {
            return;
        };
        let Some(p) = self.player.as_ref() else {
            return;
        };
        let at = [
            p.position.x.floor() as i32,
            p.position.y.floor() as i32,
            p.position.z.floor() as i32,
        ];
        let facts = self.res.facts();
        let (origin, ext) = (s.origin, extent(s));
        // (distance squared, world position, colour index or none when wrong)
        let mut found: Vec<(i32, [i32; 3], Option<usize>)> = Vec::new();
        for region in &s.regions {
            let base: [i32; 3] = std::array::from_fn(|a| s.origin[a] + region.offset[a]);
            let (mut lo, mut hi) = ([0; 3], [0; 3]);
            for a in 0..3 {
                lo[a] = (at[a] - RADIUS - base[a]).max(0);
                hi[a] = (at[a] + RADIUS - base[a]).min(region.size[a] - 1);
            }
            if let Some(layer) = s.layer {
                let rel = s.origin[1] + layer - base[1];
                lo[1] = lo[1].max(rel);
                hi[1] = hi[1].min(rel);
            }
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    for x in lo[0]..=hi[0] {
                        let index = (y as usize * region.size[2] as usize + z as usize)
                            * region.size[0] as usize
                            + x as usize;
                        let Some(&entry) = region.cells.get(index) else {
                            continue;
                        };
                        let entry = entry as usize;
                        if region.air[entry] {
                            continue;
                        }
                        let (wx, wy, wz) = (base[0] + x, base[1] + y, base[2] + z);
                        let state = self.world.block(wx, wy, wz);
                        let name: &str = &facts.get(state).name;
                        if name == region.palette[entry].as_str() {
                            continue;
                        }
                        let kind = facts.is_air(state).then_some(entry);
                        let d = [wx - at[0], wy - at[1], wz - at[2]];
                        found.push((d[0] * d[0] + d[1] * d[1] + d[2] * d[2], [wx, wy, wz], kind));
                    }
                }
            }
        }
        drop(guard);
        found.sort_by_key(|f| f.0);
        DRAWN.store(found.len().min(MAX_BOXES), Ordering::Relaxed);
        let mut lines = Vec::new();
        let mut quads = Vec::new();
        // The schematic's footprint in yellow and its corner in cyan, so it can be found.
        let corner = origin.map(f64::from);
        let far = [
            corner[0] + f64::from(ext[0]),
            corner[1] + f64::from(ext[1]),
            corner[2] + f64::from(ext[2]),
        ];
        lines.extend(box_geometry(corner, far, 0xC0FF_D54F, 0).0);
        let (l, q) = box_geometry(
            corner.map(|v| v - 0.01),
            corner.map(|v| v + 1.01),
            0xFF00_E5FF,
            0x6000_E5FF,
        );
        lines.extend(l);
        quads.extend(q);
        lines.push(WorldLine::new(
            [corner[0] + 0.5, corner[1], corner[2] + 0.5],
            [corner[0] + 0.5, corner[1] + 40.0, corner[2] + 0.5],
            0xFF00_E5FF,
            3.0,
            WorldDepth::Tested,
        ));
        for &(_, [x, y, z], kind) in found.iter().take(MAX_BOXES) {
            let (rgb, line_alpha, fill_alpha) = match kind {
                Some(entry) => (KINDS[entry % KINDS.len()], 0xB0, 0x38),
                None => (0xFF4040, 0xE0, 0x50),
            };
            let (e, min, max) = (
                0.003,
                [f64::from(x), f64::from(y), f64::from(z)],
                [f64::from(x + 1), f64::from(y + 1), f64::from(z + 1)],
            );
            let (l, q) = box_geometry(
                min.map(|v| v - e),
                max.map(|v| v + e),
                (line_alpha << 24) | rgb,
                (fill_alpha << 24) | rgb,
            );
            lines.extend(l);
            quads.extend(q);
        }
        let _ = draw.lines(&lines);
        let _ = draw.quads(&quads);
    }
}

/// The blocks LiteMiner would break with the one in the crosshair, found again every few frames.
static LITEMINER_CACHE: Mutex<Option<([i32; 3], u32, Vec<[i32; 3]>)>> = Mutex::new(None);
static LITEMINER_FRAME: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

impl Game<'_> {
    /// The preview of LiteMiner (`.lm`), vein miner (`.vm`) and tree capitator (`.tc`): an outline
    /// round every block the next break takes along, the block you aim at first.
    pub(crate) fn draw_liteminer(&self, draw: &mut horizon_client::world_geometry::WorldGeometry) {
        use std::sync::atomic::Ordering::Relaxed;
        let clear = || {
            crate::game::LITEMINER_PREVIEW.store(0, Relaxed);
        };
        if self.creative
            || !(crate::game::LITEMINER.load(Relaxed)
                || crate::game::VEIN_MINER.load(Relaxed)
                || crate::game::TREE_CAPITATOR.load(Relaxed))
        {
            clear();
            return;
        }
        let Some(hit) = self.pick() else {
            clear();
            return;
        };
        let frame = LITEMINER_FRAME.fetch_add(1, Relaxed);
        let mut cache = LITEMINER_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let fresh = cache
            .as_ref()
            .is_some_and(|(pos, stamp, _)| *pos == hit.pos && frame.wrapping_sub(*stamp) < 10);
        if !fresh {
            let found = self.liteminer_find(hit.pos);
            *cache = Some((hit.pos, frame, found));
        }
        let boxes = cache.as_ref().map(|c| c.2.clone()).unwrap_or_default();
        drop(cache);
        crate::game::LITEMINER_PREVIEW.store(boxes.len() as u32, Relaxed);
        if boxes.len() < 2 {
            return;
        }
        let mut lines = Vec::new();
        let mut quads = Vec::new();
        for (i, &[x, y, z]) in boxes.iter().take(200).enumerate() {
            let (line, fill) = if i == 0 {
                (0xFFFF_FFFFu32, 0x2000_E5FFu32)
            } else {
                (0xD055_FFFF, 0x2855_FFFF)
            };
            let e = 0.004;
            let (l, q) = box_geometry(
                [f64::from(x) - e, f64::from(y) - e, f64::from(z) - e],
                [f64::from(x + 1) + e, f64::from(y + 1) + e, f64::from(z + 1) + e],
                line,
                fill,
            );
            lines.extend(l);
            quads.extend(q);
        }
        let _ = draw.lines(&lines);
        let _ = draw.quads(&quads);
    }

    /// The aimed block and the ones the same rules as `break_connected` would break with it.
    fn liteminer_find(&self, origin: [i32; 3]) -> Vec<[i32; 3]> {
        use std::sync::atomic::Ordering::Relaxed;
        let facts = self.res.facts();
        let state = self.world.block(origin[0], origin[1], origin[2]);
        if facts.is_air(state) {
            return Vec::new();
        }
        let name: &str = &facts.get(state).name;
        let ore = name.ends_with("_ore") || name == "minecraft:ancient_debris";
        let log = ["_log", "_stem", "_wood", "_hyphae"]
            .iter()
            .any(|end| name.ends_with(end));
        let careful = [
            "chest", "barrel", "shulker", "furnace", "smoker", "spawner", "beacon", "hopper",
            "dropper", "dispenser", "_bed", "sign", "banner", "head", "skull", "frame", "door",
            "anvil", "enchanting", "brewing", "crafting", "lectern", "campfire", "command",
        ]
        .iter()
        .any(|part| name.contains(part));
        let limit: usize = if ore && crate::game::VEIN_MINER.load(Relaxed) {
            64
        } else if log && crate::game::TREE_CAPITATOR.load(Relaxed) {
            160
        } else if crate::game::LITEMINER.load(Relaxed) && !careful {
            crate::game::LITEMINER_LIMIT.load(Relaxed).clamp(1, 128) as usize
        } else {
            return Vec::new();
        };
        let include_leaves = log && crate::game::TREE_CAPITATOR.load(Relaxed);
        let mode = crate::game::LITEMINER_MODE.load(Relaxed);
        if mode != 0
            && crate::game::LITEMINER.load(Relaxed)
            && !(ore && crate::game::VEIN_MINER.load(Relaxed))
            && !(log && crate::game::TREE_CAPITATOR.load(Relaxed))
        {
            return self.liteminer_shape(origin, mode, limit);
        }
        let family = |n: &str| -> String {
            match n.strip_prefix("minecraft:deepslate_") {
                Some(rest) if rest.ends_with("_ore") => format!("minecraft:{rest}"),
                _ => n.to_string(),
            }
        };
        let want = family(name);
        let mut seen = std::collections::HashSet::new();
        seen.insert(origin);
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(origin);
        let mut out = vec![origin];
        'search: while let Some(at) = queue.pop_front() {
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let next = [at[0] + dx, at[1] + dy, at[2] + dz];
                        if !seen.insert(next) {
                            continue;
                        }
                        let state = self.world.block(next[0], next[1], next[2]);
                        let kind: &str = &facts.get(state).name;
                        let same = kind == want || family(kind) == want;
                        let leaf = include_leaves && kind.ends_with("_leaves");
                        if !same && !leaf {
                            continue;
                        }
                        queue.push_back(next);
                        if out.len() > limit {
                            break 'search;
                        }
                        out.push(next);
                    }
                }
            }
        }
        out
    }
}

impl Game<'_> {
    /// The next LiteMiner shape: shapeless, tunnel, staircase down, staircase up.
    pub(crate) fn liteminer_next_mode(&mut self) {
        use std::sync::atomic::Ordering::Relaxed;
        let next = (crate::game::LITEMINER_MODE.load(Relaxed) + 1)
            % crate::game::LITEMINER_MODES.len() as u32;
        crate::game::LITEMINER_MODE.store(next, Relaxed);
        let text = horizon_client::text::Text::literal(format!(
            "LiteMiner: {}",
            crate::game::LITEMINER_MODES[next as usize]
        ));
        self.titles.set_overlay(text, false);
    }

    /// The cells of a tunnel (a line along where you look) or a staircase (two high, going down
    /// or up the way you face), `origin` first; air, unbreakable and careful blocks left out.
    pub(crate) fn liteminer_shape(&self, origin: [i32; 3], mode: u32, limit: usize) -> Vec<[i32; 3]> {
        let Some((_, d)) = self.aim() else {
            return vec![origin];
        };
        let axis = (0..3)
            .max_by(|&a, &b| d[a].abs().total_cmp(&d[b].abs()))
            .unwrap_or(0);
        let sign = if d[axis] < 0.0 { -1 } else { 1 };
        let horizontal = if d[0].abs() >= d[2].abs() {
            [if d[0] < 0.0 { -1 } else { 1 }, 0, 0]
        } else {
            [0, 0, if d[2] < 0.0 { -1 } else { 1 }]
        };
        let mut cells: Vec<[i32; 3]> = Vec::new();
        if mode == 1 {
            for k in 0..limit as i32 {
                let mut at = origin;
                at[axis] += sign * k;
                cells.push(at);
            }
        } else {
            let rise = if mode == 3 { 1 } else { -1 };
            for k in 0..(limit as i32 / 2).max(1) {
                let base = [
                    origin[0] + horizontal[0] * k,
                    origin[1] + rise * k,
                    origin[2] + horizontal[2] * k,
                ];
                cells.push(base);
                cells.push([base[0], base[1] + 1, base[2]]);
            }
        }
        let facts = self.res.facts();
        cells
            .into_iter()
            .filter(|&p| {
                if p == origin {
                    return true;
                }
                let state = self.world.block(p[0], p[1], p[2]);
                if facts.is_air(state) {
                    return false;
                }
                let info = facts.get(state);
                let name: &str = &info.name;
                info.hardness != -1.0
                    && ![
                        "chest", "barrel", "shulker", "furnace", "smoker", "spawner", "beacon",
                        "hopper", "dropper", "dispenser", "_bed", "sign", "banner", "head",
                        "skull", "frame", "door", "anvil", "enchanting", "brewing", "crafting",
                        "lectern", "campfire", "command",
                    ]
                    .iter()
                    .any(|part| name.contains(part))
            })
            .collect()
    }
}

/// The lines of `.border`, kept until the player moves a block or a few frames pass (so
/// broken and placed blocks show).
struct BorderCache {
    centre: [i32; 3],
    radius: i32,
    age: u32,
    lines: Vec<WorldLine>,
}

static BORDER_CACHE: Mutex<Option<BorderCache>> = Mutex::new(None);

impl Game<'_> {
    /// `.border`: the edges of the open faces of full blocks near the player.
    pub(crate) fn draw_border(&self, draw: &mut horizon_client::world_geometry::WorldGeometry) {
        use std::sync::atomic::Ordering::Relaxed;
        let mut cache = BORDER_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if !crate::game::BORDER.load(Relaxed) {
            *cache = None;
            return;
        }
        let Some(p) = self.player.as_ref() else {
            return;
        };
        let centre = [
            p.position.x.floor() as i32,
            p.position.y.floor() as i32 + 1,
            p.position.z.floor() as i32,
        ];
        let radius = crate::game::BORDER_RADIUS.load(Relaxed);
        let fresh = cache
            .as_ref()
            .is_some_and(|c| c.centre == centre && c.radius == radius && c.age < 20);
        if !fresh {
            *cache = Some(BorderCache {
                centre,
                radius,
                age: 0,
                lines: self.border_lines(centre, radius),
            });
        }
        if let Some(c) = cache.as_mut() {
            c.age += 1;
            // Nearest first: when the renderer is full, only the far ones are left out.
            for batch in c.lines.chunks(128) {
                if draw.lines(batch).is_err() {
                    break;
                }
            }
        }
    }

    fn border_lines(&self, centre: [i32; 3], radius: i32) -> Vec<WorldLine> {
        let facts = self.res.facts();
        let full = |p: [i32; 3]| facts.get(self.world.block(p[0], p[1], p[2])).full_collision;
        // One unit edge: its axis, its place on the two other axes, then along the axis.
        // The value is the way out of the faces that share it, so the line is not buried.
        let mut edges = std::collections::BTreeMap::<(usize, i32, i32, i32), [i32; 2]>::new();
        for x in centre[0] - radius..=centre[0] + radius {
            for y in centre[1] - radius..=centre[1] + radius {
                for z in centre[2] - radius..=centre[2] + radius {
                    let block = [x, y, z];
                    if !full(block) {
                        continue;
                    }
                    for side in 0..6 {
                        let normal = side / 2;
                        let out = if side % 2 == 0 { -1 } else { 1 };
                        let mut next = block;
                        next[normal] += out;
                        if full(next) {
                            continue;
                        }
                        let mut corner = block;
                        corner[normal] += i32::from(out > 0);
                        for axis in 0..3 {
                            if axis == normal {
                                continue;
                            }
                            let across = 3 - axis - normal;
                            let others = [(axis + 1) % 3, (axis + 2) % 3];
                            for step in 0..2 {
                                let mut at = corner;
                                at[across] += step;
                                let key = (axis, at[others[0]], at[others[1]], at[axis]);
                                let push = edges.entry(key).or_insert([0; 2]);
                                push[usize::from(others[1] == normal)] += out;
                            }
                        }
                    }
                }
            }
        }
        // Join edges that run on in a straight line, to draw far fewer lines.
        let mut runs: Vec<(usize, i32, i32, [i32; 2], i32, i32)> = Vec::new();
        for ((axis, u, v, w), push) in edges {
            let push = push.map(i32::signum);
            match runs.last_mut() {
                Some(r) if (r.0, r.1, r.2, r.3, r.5) == (axis, u, v, push, w) => r.5 = w + 1,
                _ => runs.push((axis, u, v, push, w, w + 1)),
            }
        }
        runs.sort_by_key(|&(axis, u, v, _, from, to)| {
            let along = centre[axis] - centre[axis].clamp(from, to);
            let a = centre[(axis + 1) % 3] - u;
            let b = centre[(axis + 2) % 3] - v;
            along * along + a * a + b * b
        });
        runs.into_iter()
            .map(|(axis, u, v, push, from, to)| {
                let mut a = [0.0f64; 3];
                a[(axis + 1) % 3] = f64::from(u) + 0.003 * f64::from(push[0]);
                a[(axis + 2) % 3] = f64::from(v) + 0.003 * f64::from(push[1]);
                let mut b = a;
                a[axis] = f64::from(from);
                b[axis] = f64::from(to);
                WorldLine::new(a, b, 0xC000_0000, 1.5, WorldDepth::Tested)
            })
            .collect()
    }
}

impl Game<'_> {
    /// `.sound`: rays through the blocks, from the listener to each sound (muffling) and
    /// out all round (echo where the listener is shut in).
    pub(crate) fn sound_physics_tick(&mut self) {
        if !crate::game::SOUND_PHYSICS.load(std::sync::atomic::Ordering::Relaxed) {
            self.audio.set_physics(None);
            return;
        }
        let ear = self.audio.listener;
        let facts = self.res.facts();
        let full = |p: [i32; 3]| facts.get(self.world.block(p[0], p[1], p[2])).full_collision;
        let cell = |p: [f64; 3]| p.map(|v| v.floor() as i32);
        let blocked: Vec<(u64, f32)> = self
            .audio
            .physics_sources()
            .into_iter()
            .map(|(id, at)| {
                let d: [f64; 3] = std::array::from_fn(|a| at[a] - ear[a]);
                let length = d.iter().map(|v| v * v).sum::<f64>().sqrt();
                if length > 48.0 {
                    return (id, 0.0);
                }
                let steps = (length * 3.0).ceil() as i32;
                let (mut last, mut walls) = (cell(ear), 0u8);
                for i in 1..steps {
                    let t = f64::from(i) / f64::from(steps);
                    let here = cell(std::array::from_fn(|a| ear[a] + d[a] * t));
                    if here != last && here != cell(at) && full(here) {
                        walls = walls.saturating_add(1);
                    }
                    last = here;
                }
                (id, (f32::from(walls) / 3.0).min(1.0))
            })
            .collect();
        let (mut hits, mut rays, mut far) = (0.0f32, 0.0f32, 0.0f32);
        for x in -1i32..=1 {
            for y in -1i32..=1 {
                for z in -1i32..=1 {
                    // The six faces and the eight corners of a cube.
                    let kind = x.abs() + y.abs() + z.abs();
                    if kind != 1 && kind != 3 {
                        continue;
                    }
                    rays += 1.0;
                    let scale = 0.5 / f64::from(kind).sqrt();
                    for i in 1..=32 {
                        let t = scale * f64::from(i);
                        let at = [
                            ear[0] + f64::from(x) * t,
                            ear[1] + f64::from(y) * t,
                            ear[2] + f64::from(z) * t,
                        ];
                        if full(cell(at)) {
                            hits += 1.0;
                            far += i as f32 / 32.0;
                            break;
                        }
                    }
                }
            }
        }
        let shut = ((hits / rays - 0.6) / 0.35).clamp(0.0, 1.0);
        let size = if hits > 0.0 { far / hits } else { 0.0 };
        let wet = shut * (0.45 + 0.55 * size);
        self.audio.set_physics(Some((&blocked, wet)));
    }
}
