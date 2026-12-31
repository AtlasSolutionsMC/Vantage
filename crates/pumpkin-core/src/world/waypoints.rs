use super::World;
use crate::entity::{EntityBase, player::Player};
use pumpkin_data::attributes::Attributes;
use pumpkin_data::entity::EntityPose;
use pumpkin_nbt::NbtCompound;
use pumpkin_protocol::java::client::play::{
    CWaypoint, TrackedWaypoint, WaypointIcon, WaypointOperation, WaypointTarget,
};
use pumpkin_util::{identifier::Identifier, math::position::BlockPos, text::color::NamedColor};
use std::sync::{Arc, PoisonError, atomic::Ordering};

const REALLY_FAR_DISTANCE: f64 = 332.0;
const MIN_ANGLE_CHANGE: f32 = 0.008_726_646;

#[derive(Default, Clone, PartialEq)]
pub(crate) struct Icon {
    pub style: Option<Arc<str>>,
    pub color: Option<i32>,
}

impl Icon {
    pub(crate) fn write(&self, nbt: &mut NbtCompound) {
        if self.style.is_none() && self.color.is_none() {
            return;
        }
        let mut icon = NbtCompound::new();
        icon.put_string(
            "style",
            self.style
                .as_deref()
                .unwrap_or("minecraft:default")
                .to_owned(),
        );
        if let Some(color) = self.color {
            icon.put_int("color", color);
        }
        nbt.put_compound("locator_bar_icon", icon);
    }
    pub(crate) fn read(nbt: &NbtCompound) -> Self {
        let Some(icon) = nbt.get_compound("locator_bar_icon") else {
            return Self::default();
        };
        let style = icon
            .get_string("style")
            .and_then(|id| id.parse::<Identifier>().ok())
            .map(|id| id.to_string())
            .filter(|id| id != "minecraft:default")
            .map(Arc::from);
        Self {
            style,
            color: icon.get_int("color"),
        }
    }
}

pub(crate) struct Tracked {
    icon: Icon,
    target: WaypointTarget,
}

fn range(entity: &dyn EntityBase) -> f64 {
    let Some(living) = entity.get_living_entity() else {
        return 0.0;
    };
    if !living.is_alive()
        || (entity.get_player().is_some() && living.entity.pose.load() == EntityPose::Crouching)
        || living.entity.invisible.load(Ordering::Relaxed)
    {
        return 0.0;
    }
    living.get_attribute_value(&Attributes::WAYPOINT_TRANSMIT_RANGE)
}

impl World {
    pub(crate) fn transmitters(&self) -> Vec<(Arc<dyn EntityBase>, f64)> {
        self.players
            .load()
            .iter()
            .map(|p| p.clone() as Arc<dyn EntityBase>)
            .chain(self.entities.load().iter().cloned())
            .filter_map(|entity| {
                let range = range(entity.as_ref());
                (range > 0.0).then_some((entity, range))
            })
            .collect()
    }

    pub(crate) fn sync_waypoints(&self) {
        let sources = if self.level_info.load().game_rules.locator_bar {
            self.transmitters()
        } else {
            Vec::new()
        };
        let mut visible = Vec::with_capacity(sources.len());
        for (entity, range) in &sources {
            let Some(living) = entity.get_living_entity() else {
                continue;
            };
            let mut icon = living
                .waypoint_icon
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            if icon.color.is_none()
                && let Some(color) = entity.get_team().and_then(|t| t.color)
            {
                let rgb = color.to_rgb();
                icon.color = Some(if color == NamedColor::Black {
                    -13_619_152
                } else {
                    i32::from_be_bytes([0, rgb.red, rgb.green, rgb.blue])
                });
            }
            visible.push((entity.as_ref(), *range, icon));
        }
        for player in self.players.load_full().iter() {
            if !player.client.spawn_pending()
                && std::ptr::eq(player.get_entity().world.load().as_ref(), self)
            {
                player.update_waypoints(&visible);
            }
        }
    }
}

impl Player {
    fn update_waypoints(&self, sources: &[(&dyn EntityBase, f64, Icon)]) {
        let receive = self
            .living_entity
            .get_attribute_value(&Attributes::WAYPOINT_RECEIVE_RANGE);
        let origin = self.get_entity().pos.load();
        let watched = self.watched_section.load();
        let mut packets = Vec::new();
        let mut old = self
            .tracked_waypoints
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut next = std::collections::HashMap::with_capacity(old.len());
        for &(entity, transmit, ref icon) in sources {
            let source = entity.get_entity();
            let id = source.entity_uuid;
            if receive <= 0.0 || self.gameprofile.id == id || !self.can_see(&id) {
                continue;
            }
            let pos = source.pos.load();
            let distance = pos.squared_distance_to_vec(&origin);
            if !self.is_spectator()
                && (entity.is_spectator()
                    || distance >= transmit.min(receive).powi(2)
                    || self.get_entity().rides_through(source.entity_id))
            {
                continue;
            }
            let chunk = source.chunk_pos.load();
            let target = if distance > REALLY_FAR_DISTANCE * REALLY_FAR_DISTANCE {
                WaypointTarget::Azimuth((origin.x - pos.x).atan2(pos.z - origin.z) as f32)
            } else if watched.is_within_distance(chunk.x, chunk.y) {
                WaypointTarget::Position(BlockPos::floored_v(pos))
            } else {
                WaypointTarget::Chunk {
                    x: chunk.x,
                    z: chunk.y,
                }
            };
            let mut operation = WaypointOperation::Track;
            if let Some(previous) = old.remove(&id) {
                if previous.icon == *icon
                    && std::mem::discriminant(&previous.target) == std::mem::discriminant(&target)
                {
                    if previous.target == target
                        || matches!(
                            (&previous.target, &target),
                            (WaypointTarget::Azimuth(a), WaypointTarget::Azimuth(b))
                                if (a - b).abs() <= MIN_ANGLE_CHANGE
                        )
                    {
                        next.insert(id, previous);
                        continue;
                    }
                    operation = WaypointOperation::Update;
                } else {
                    packets.push(CWaypoint::remove(id));
                }
            }
            packets.push(CWaypoint::new(
                operation,
                TrackedWaypoint {
                    identifier: id,
                    icon: Some(WaypointIcon {
                        style: icon.style.as_deref(),
                        color: icon.color,
                    }),
                    target: target.clone(),
                },
            ));
            next.insert(
                id,
                Tracked {
                    icon: icon.clone(),
                    target,
                },
            );
        }
        packets.extend(old.keys().copied().map(CWaypoint::remove));
        *old = next;
        drop(old);
        for packet in packets {
            self.try_send_client_packet(&packet);
        }
    }
}
