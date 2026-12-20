use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::entity::player::Player;

/// Counts of active and sleeping players in a world, mirroring vanilla `SleepStatus`.
#[derive(Default)]
pub struct SleepStatus {
    active_players: i64,
    sleeping_players: i64,
}

/// Players ignored for sleeping by a plugin count as neither active nor sleeping.
fn counts_for_sleep(player: &Player) -> bool {
    !player.sleeping_ignored.load(Ordering::Relaxed)
}

impl SleepStatus {
    #[must_use]
    pub fn are_enough_sleeping(&self, sleep_percentage_needed: i64) -> bool {
        self.sleeping_players >= self.sleepers_needed(sleep_percentage_needed)
    }

    #[must_use]
    pub fn are_enough_deep_sleeping(
        &self,
        sleep_percentage_needed: i64,
        players: &[Arc<Player>],
    ) -> bool {
        let deep_sleepers = players
            .iter()
            .filter(|player| counts_for_sleep(player) && player.is_sleeping_long_enough())
            .count() as i64;
        deep_sleepers >= self.sleepers_needed(sleep_percentage_needed)
    }

    #[must_use]
    pub fn sleepers_needed(&self, sleep_percentage_needed: i64) -> i64 {
        let needed = (self.active_players * sleep_percentage_needed) as f32 / 100.0;
        (needed.ceil() as i64).max(1)
    }

    pub const fn remove_all_sleepers(&mut self) {
        self.sleeping_players = 0;
    }

    #[must_use]
    pub const fn amount_sleeping(&self) -> i64 {
        self.sleeping_players
    }

    /// Recounts `players` and returns whether the sleep status should be announced.
    pub fn update(&mut self, players: &[Arc<Player>]) -> bool {
        let old_active_players = self.active_players;
        let old_sleeping_players = self.sleeping_players;
        self.active_players = 0;
        self.sleeping_players = 0;

        for player in players {
            if !player.is_spectator() && counts_for_sleep(player) {
                self.active_players += 1;
                if player.is_sleeping() {
                    self.sleeping_players += 1;
                }
            }
        }

        (old_sleeping_players > 0 || self.sleeping_players > 0)
            && (old_active_players != self.active_players
                || old_sleeping_players != self.sleeping_players)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::ai::test_support;
    use pumpkin_util::{GameMode, math::position::BlockPos};

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn three_active_players_need_two_deep_sleepers_at_one_hundred_ticks()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let server = test_support::server(&folder).await?;
        let world = server.get_world_from_dimension(&pumpkin_data::dimension::Dimension::OVERWORLD);
        let (first, _first_peer) = test_support::java_sound_recipient(&server, &world, "First")?;
        let (second, _second_peer) = test_support::java_sound_recipient(&server, &world, "Second")?;
        let (third, _third_peer) = test_support::java_sound_recipient(&server, &world, "Third")?;
        let (spectator, _spectator_peer) =
            test_support::java_sound_recipient(&server, &world, "Spectator")?;
        spectator.gamemode.store(GameMode::Spectator);
        let players = [first.clone(), second.clone(), third, spectator];

        first.sleep(BlockPos::new(1, 64, 1));
        second.sleep(BlockPos::new(2, 64, 1));
        first.sleeping_since.store(Some(100));
        second.sleeping_since.store(Some(99));
        let mut status = SleepStatus::default();
        status.update(&players);
        assert_eq!(status.sleepers_needed(50), 2);
        assert_eq!(status.sleepers_needed(100), 3);
        assert!(status.are_enough_sleeping(50));
        assert!(!status.are_enough_deep_sleeping(50, &players));

        second.sleeping_since.store(Some(100));
        assert!(status.are_enough_deep_sleeping(50, &players));
        server.shutdown().await;
        Ok(())
    }
}
