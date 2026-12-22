//! A companion: a mannequin (the player model, with its own name and skin) that follows the
//! nearest player the way a pet would, and wanders and looks about while you stand still.
//!
//! `.bot` in chat arms the next mannequin that ticks; it is then a companion and gets these
//! goals. A mannequin from a datapack or `/summon` stays the still statue it is.
use super::{
    Mob, MobWorld, Species,
    goals::{
        Cx, Float, Goal, LOOK, LookAtPlayer, MOVE, RandomLookAround, Stroll, goal_clone, reduced,
    },
};
use horizon_core::geometry::{Aabb, Vec3};
use horizon_core::random::RandomSource;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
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
    let g = &mut m.ai.goals;
    g.add(1, Float);
    g.add(5, FollowPlayer { recalc: 0 });
    g.add(8, Stroll::avoiding_water(0.6));
    g.add(10, LookAtPlayer::new(8.0));
    g.add(10, RandomLookAround::default());
}

/// How far the nearest player is, squared.
fn distance_sqr(m: &Mob, w: &MobWorld) -> Option<f64> {
    w.selected_player().map(|p| m.distance_sqr(p.position))
}

/// Walks to the player when more than five blocks away, until two and a half; a long way off, it
/// appears beside the player.
#[derive(Clone, Debug)]
struct FollowPlayer {
    recalc: i32,
}
impl Goal for FollowPlayer {
    goal_clone!();
    fn flags(&self) -> u8 {
        MOVE | LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        distance_sqr(m, cx.w).is_some_and(|d| d >= 25.0)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        !m.ai.nav.is_done() && distance_sqr(m, cx.w).is_some_and(|d| d > 6.25)
    }
    fn start(&mut self, _: &mut Mob, _: &mut Cx) {
        self.recalc = 0;
    }
    fn stop(&mut self, m: &mut Mob, _: &mut Cx) {
        m.nav_stop();
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(p) = cx.w.selected_player() else {
            return;
        };
        let (at, eye) = (p.position, p.eye[1]);
        let far = m.distance_sqr(at);
        if far < 400.0 {
            let max = m.max_head_x_rot();
            m.look_at_speed([at.x, eye, at.z], 10.0, max);
        }
        self.recalc -= 1;
        if self.recalc <= 0 {
            self.recalc = reduced(10);
            if far >= 400.0 {
                teleport_near(m, cx.w, at);
            } else {
                // A walking pace of about 0.22 (a run past eight blocks), whatever the base is.
                let want = if far > 64.0 { 0.30 } else { 0.22 };
                let speed = want / m.movement_speed().max(0.01);
                m.nav_move_to_entity(cx.w, [at.x, at.y, at.z], 0, speed);
            }
        }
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
