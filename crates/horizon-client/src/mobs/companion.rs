//! A companion: a mannequin (the player model, with its own name and skin) that follows the
//! nearest player the way a pet would, and wanders and looks about while you stand still.
//!
//! `.bot` in chat arms the next mannequin that ticks; it is then a companion and walks to you. A mannequin from a datapack or `/summon` stays the still statue it is.
use super::{
    Mob, MobWorld, Species,
    goals::{Float, LookAtPlayer, RandomLookAround},
};
use horizon_core::geometry::{Aabb, Vec3};
use horizon_core::random::RandomSource;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering},
};

/// The next mannequin to tick becomes a companion (set by `.bot`).
pub static ARMED: AtomicBool = AtomicBool::new(false);
/// The ids of the companions this session.
static IDS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Whether `m` is a companion. An armed mannequin that is not one yet becomes one here, with its
/// goals.
pub fn is_companion(m: &mut Mob) -> bool {
    if m.species() != Species::Mannequin {
        return false;
    }
    let mut ids = IDS.lock().unwrap_or_else(|e| e.into_inner());
    if ids.contains(&m.id) {
        return true;
    }
    if ARMED.swap(false, Ordering::Relaxed) {
        ids.push(m.id);
        drop(ids);
        register(m);
        return true;
    }
    false
}

fn register(m: &mut Mob) {
    // The walking is `drive`; the goals only keep it afloat and looking about.
    m.ai.goals.clear();
    let g = &mut m.ai.goals;
    g.add(1, Float);
    g.add(10, LookAtPlayer::new(8.0));
    g.add(10, RandomLookAround::default());
}

/// Ticks seen, walking orders given and the last distance (tenths of a block), for `.bot info`.
pub static TICKS: AtomicU32 = AtomicU32::new(0);
pub static MOVES: AtomicU32 = AtomicU32::new(0);
pub static DIST10: AtomicU32 = AtomicU32::new(0);

/// How many companions this session.
pub fn count() -> usize {
    IDS.lock().unwrap_or_else(|e| e.into_inner()).len()
}

/// Called each tick for every mannequin. A companion walks straight to the nearest player when
/// more than four blocks away (a run past eight), and appears beside them a long way off.
pub fn drive(m: &mut Mob, w: &MobWorld) {
    if m.species() != Species::Mannequin || !m.alive() {
        return;
    }
    if !IDS.lock().unwrap_or_else(|e| e.into_inner()).contains(&m.id) {
        return;
    }
    TICKS.fetch_add(1, Ordering::Relaxed);
    let Some(p) = w.selected_player() else {
        return;
    };
    let (at, eye) = (p.position, p.eye[1]);
    let far = m.distance_sqr(at);
    DIST10.store((far.sqrt() * 10.0) as u32, Ordering::Relaxed);
    if far >= 400.0 {
        teleport_near(m, w, at);
        return;
    }
    if far > 16.0 {
        let max = m.max_head_x_rot();
        m.look_at_speed([at.x, eye, at.z], 10.0, max);
        let speed = if far > 64.0 { 1.3 } else { 1.0 };
        m.ai.mov.set_wanted(at.x, at.y, at.z, speed);
        MOVES.fetch_add(1, Ordering::Relaxed);
    }
}

/// Ten tries at a spot two to three blocks from the player.
fn teleport_near(m: &mut Mob, w: &MobWorld, at: Vec3) {
    let base = [
        at.x.floor() as i32,
        at.y.floor() as i32,
        at.z.floor() as i32,
    ];
    for _ in 0..10 {
        let xd = m.random.next_int_bound(7).unwrap_or(0) - 3;
        let zd = m.random.next_int_bound(7).unwrap_or(0) - 3;
        if xd.abs() < 2 && zd.abs() < 2 {
            continue;
        }
        let yd = m.random.next_int_bound(3).unwrap_or(0) - 1;
        let p = [base[0] + xd, base[1] + yd, base[2] + zd];
        if can_stand(m, w, p) {
            super::living::teleports::snap_to_with(
                m,
                Vec3::new(
                    f64::from(p[0]) + 0.5,
                    f64::from(p[1]),
                    f64::from(p[2]) + 0.5,
                ),
                w.section_writer.clone(),
            );
            m.nav_stop();
            return;
        }
    }
}

/// A solid floor, no fluid, no collision: the same as a pet's `canTeleportTo`.
fn can_stand(m: &Mob, w: &MobWorld, p: [i32; 3]) -> bool {
    let below = w.facts.get(w.world.block(p[0], p[1] - 1, p[2]));
    if !below.full_collision || below.name.ends_with("_leaves") {
        return false;
    }
    let here = w.facts.get(w.world.block(p[0], p[1], p[2]));
    if here.fluid != crate::blocks::Fluid::None {
        return false;
    }
    let half = f64::from(m.width()) / 2.0;
    let (x, y, z) = (
        f64::from(p[0]) + 0.5,
        f64::from(p[1]),
        f64::from(p[2]) + 0.5,
    );
    w.no_collision(Aabb::new(
        Vec3::new(x - half, y, z - half),
        Vec3::new(x + half, y + f64::from(m.height()), z + half),
    ))
}
