//! Breaking blocks: a held tool mining a block, `break_block` and the player's break with its drops
//! (`Block.popResource` for a broken block), the destroy-progress cracks shown to everyone, and a
//! bundle dropping its content.
use super::*;

impl Game<'_> {
    /// `ItemStack.mineBlock` for the held stack once a survival player has
    /// mined the block `name`: an item with a `tool` component counts as used
    /// and loses its `damage_per_block` on a block that doesn't break
    /// instantly (`ShearsItem`: on any block but fire).
    pub(super) fn mine_block_with_held(&mut self, name: &str, hardness: f32) {
        let Some(stack) = self.inventory[self.selected].clone() else {
            return;
        };
        let Some(per_block) = self.items().mining_damage(&stack) else {
            return;
        };
        let max = self.items().mining_damage_capacity(&stack);
        let wears = if &*stack.item == "minecraft:shears" {
            !self.items().block_in_tag("minecraft:fire", name)
        } else {
            hardness != 0.0
        };
        if wears && per_block > 0 && max > 0 {
            self.damage_held(per_block);
        }
        self.award_stat("used", &stack.item, 1);
    }

    pub(super) fn break_block(&mut self, pos: [i32; 3]) -> Result<()> {
        self.carrier_break_block(pos)
    }

    /// `ServerPlayerGameMode.destroyBlock`: whether the block was removed.
    /// A break inside another (a mod breaking more blocks from its
    /// `native_destroy_block`) keeps the outer break's own events.
    pub(super) fn player_break_block(&mut self, pos: [i32; 3]) -> Result<bool> {
        // The block's name before it goes, for the vein miner and the tree capitator.
        let name = self
            .res
            .facts()
            .get(self.world.block(pos[0], pos[1], pos[2]))
            .name
            .to_string();
        let outer = self.lan_break_pos.replace(pos);
        let broken = self.with_player_actor(|game| game.break_block_as_player(pos));
        self.lan_break_pos = outer;
        if matches!(broken, Ok(true)) {
            self.break_connected(pos, &name);
        }
        broken
    }

    /// Vein miner (ores) and tree capitator (logs), switched with `.vm` and `.tc` in chat:
    /// after a survival player's break, the blocks of the same kind joined to it break too,
    /// each as that player's own break (drops and tool wear included). It runs where the
    /// world does, so only on the player's own world, never on someone else's server.
    fn break_connected(&mut self, origin: [i32; 3], name: &str) {
        use std::sync::atomic::Ordering::Relaxed;
        thread_local! {
            static BUSY: std::cell::Cell<bool> = std::cell::Cell::new(false);
        }
        if self.creative || BUSY.with(|b| b.get()) {
            return;
        }
        let ore = name.ends_with("_ore") || name == "minecraft:ancient_debris";
        let log = ["_log", "_stem", "_wood", "_hyphae"]
            .iter()
            .any(|end| name.ends_with(end));
        // LiteMiner: any other block, except those that hold things or are placed with care.
        let careful = [
            "chest", "barrel", "shulker", "furnace", "smoker", "spawner", "beacon", "hopper",
            "dropper", "dispenser", "_bed", "sign", "banner", "head", "skull", "frame", "door",
            "anvil", "enchanting", "brewing", "crafting", "lectern", "campfire", "command",
        ]
        .iter()
        .any(|part| name.contains(part));
        let limit: u32 = if ore && crate::game::VEIN_MINER.load(Relaxed) {
            64
        } else if log && crate::game::TREE_CAPITATOR.load(Relaxed) {
            160
        } else if crate::game::LITEMINER.load(Relaxed) && !careful {
            crate::game::LITEMINER_LIMIT.load(Relaxed).clamp(1, 128)
        } else {
            return;
        };
        // LiteMiner's tunnel and staircase shapes break a fixed set of cells, not a joined vein.
        let lite = crate::game::LITEMINER.load(Relaxed)
            && !careful
            && !(ore && crate::game::VEIN_MINER.load(Relaxed))
            && !(log && crate::game::TREE_CAPITATOR.load(Relaxed));
        let mode = crate::game::LITEMINER_MODE.load(Relaxed);
        if lite && mode != 0 {
            let had_tool = self.held().is_some();
            BUSY.with(|b| b.set(true));
            for pos in self
                .liteminer_shape(origin, mode, limit as usize)
                .into_iter()
                .skip(1)
            {
                if had_tool && self.held().is_none() {
                    break;
                }
                let _ = self.with_player_actor(|game| game.break_block_as_player(pos));
            }
            BUSY.with(|b| b.set(false));
            return;
        }
        // Deepslate ores count as the same ore as the stone ones.
        let family = |n: &str| match n.strip_prefix("minecraft:deepslate_") {
            Some(rest) if rest.ends_with("_ore") => format!("minecraft:{rest}"),
            _ => n.to_string(),
        };
        let want = family(name);
        // Tree capitator also follows and breaks connected leaf blocks.
        // Leaves are included only when the original block was a log/stem/wood.
        let include_leaves = log && crate::game::TREE_CAPITATOR.load(Relaxed);
        let had_tool = self.held().is_some();
        BUSY.with(|b| b.set(true));
        let mut seen = std::collections::HashSet::new();
        seen.insert(origin);
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(origin);
        let mut broke = 0;
        'search: while let Some(at) = queue.pop_front() {
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let next = [at[0] + dx, at[1] + dy, at[2] + dz];
                        if !seen.insert(next) {
                            continue;
                        }
                        let state = self.world.block(next[0], next[1], next[2]);
                        let kind = self.res.facts().get(state).name.to_string();
                        let same_ore_or_log = family(&kind) == want;
                        let connected_leaf = include_leaves && kind.ends_with("_leaves");
                        if !same_ore_or_log && !connected_leaf {
                            continue;
                        }
                        queue.push_back(next);
                        // A tool that wore out stops the rest.
                        if broke >= limit || (had_tool && self.held().is_none()) {
                            break 'search;
                        }
                        if matches!(
                            self.with_player_actor(|game| game.break_block_as_player(next)),
                            Ok(true)
                        ) {
                            broke += 1;
                        }
                    }
                }
            }
        }
        BUSY.with(|b| b.set(false));
    }

    /// `BundleItem.dropContent`: `removeOneItemFromBundle` and `Player.drop`,
    /// then the drop sound and the used statistic.
    pub(super) fn drop_bundle_content(&mut self, slot: usize) {
        let items = self.items();
        let Some(mut bundle) = self.stack_in(slot).cloned() else {
            return;
        };
        let Some(mut contents) = horizon_client::bundle::Contents::of(items, &bundle) else {
            return;
        };
        let Some(removed) = contents.remove_one(items) else {
            return;
        };
        contents.store(&mut bundle);
        let item = Arc::clone(&bundle.item);
        *self.stack_in_mut(slot) = Some(bundle);
        let Some(position) = self.player.as_ref().map(|p| p.position) else {
            return;
        };
        let at = [position.x, position.y, position.z];
        // playRemoveOneSound, then Player.drop and playDropContentsSound at
        // the player's block.
        let pitch = 0.8 + self.world.random.next_float() * 0.4;
        self.audio
            .play(horizon_client::bundle::REMOVE_ONE, Some(at), 0.8, pitch);
        self.player_drop(removed);
        let block = BlockPos::containing(position);
        let pitch = 0.8 + self.world.random.next_float() * 0.4;
        self.audio.play(
            horizon_client::bundle::DROP_CONTENTS,
            Some([block.x, block.y, block.z].map(|v| f64::from(v) + 0.5)),
            0.8,
            pitch,
        );
        self.award_stat("used", &item, 1);
    }

    /// `ServerPlayerGameMode.tick` while a player digs: level event 2020 every
    /// fourth tick since the START (the hit sound), else 2019 (the crack only),
    /// for everyone around, the digger included (`levelEvent(null, ...)`).
    pub(super) fn destroy_progress_event(&mut self, pos: [i32; 3], face: [i32; 3], ticks: u32) {
        let id = if ticks.is_multiple_of(4) { 2020 } else { 2019 };
        let direction = horizon_core::geometry::Direction::ALL
            .iter()
            .position(|d| d.normal() == face)
            .unwrap_or(1);
        self.level_event_at(id, pos, direction as i32);
    }

    /// `LevelRenderer.destroyBlockProgress`: any stage outside 0..10 clears the breaker.
    pub(crate) fn destroy_block_progress(&mut self, breaker: i32, pos: [i32; 3], progress: i32) {
        self.expire_client_cracks();
        if (0..10).contains(&progress) {
            self.destroying
                .insert(breaker, (pos, progress as u8, self.world.game_time));
        } else {
            self.destroying.remove(&breaker);
        }
    }
}
