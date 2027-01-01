use std::io::Write;

use crate::ser::NetworkWriteExt;
use crate::{ClientPacket, VarInt, WritingError};
use pumpkin_data::packet::clientbound::play::WAYPOINT;
use pumpkin_macros::java_packet;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::version::JavaMinecraftVersion;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum WaypointOperation {
    Track = 0,
    Untrack = 1,
    Update = 2,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WaypointTarget {
    Position(BlockPos),
    Chunk { x: i32, z: i32 },
    Azimuth(f32),
    Empty,
}

#[derive(Clone, Debug)]
pub struct WaypointIcon<'a> {
    pub style: Option<&'a str>,
    pub color: Option<i32>,
}

#[derive(Clone, Debug)]
pub struct TrackedWaypoint<'a> {
    pub identifier: Uuid,
    pub icon: Option<WaypointIcon<'a>>,
    pub target: WaypointTarget,
}

impl TrackedWaypoint<'_> {
    #[must_use]
    pub const fn empty(identifier: Uuid) -> Self {
        Self {
            identifier,
            icon: None,
            target: WaypointTarget::Empty,
        }
    }

    #[must_use]
    pub const fn set_position(
        identifier: Uuid,
        icon: Option<WaypointIcon<'_>>,
        position: BlockPos,
    ) -> TrackedWaypoint<'_> {
        TrackedWaypoint {
            identifier,
            icon,
            target: WaypointTarget::Position(position),
        }
    }
}

/// Syncs tracked waypoints (`ClientboundTrackedWaypointPacket`) to client.
#[java_packet(WAYPOINT)]
pub struct CWaypoint<'a> {
    pub operation: WaypointOperation,
    pub waypoint: TrackedWaypoint<'a>,
}

impl<'a> CWaypoint<'a> {
    #[must_use]
    pub const fn new(operation: WaypointOperation, waypoint: TrackedWaypoint<'a>) -> Self {
        Self {
            operation,
            waypoint,
        }
    }

    #[must_use]
    pub const fn remove(identifier: Uuid) -> Self {
        Self {
            operation: WaypointOperation::Untrack,
            waypoint: TrackedWaypoint::empty(identifier),
        }
    }

    #[must_use]
    pub const fn add_position(
        identifier: Uuid,
        icon: Option<WaypointIcon<'a>>,
        position: BlockPos,
    ) -> Self {
        Self {
            operation: WaypointOperation::Track,
            waypoint: TrackedWaypoint::set_position(identifier, icon, position),
        }
    }

    #[must_use]
    pub const fn update_position(
        identifier: Uuid,
        icon: Option<WaypointIcon<'a>>,
        position: BlockPos,
    ) -> Self {
        Self {
            operation: WaypointOperation::Update,
            waypoint: TrackedWaypoint::set_position(identifier, icon, position),
        }
    }
}

impl ClientPacket for CWaypoint<'_> {
    fn write_packet_data(
        &self,
        mut write: impl Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        write.write_var_int(&VarInt(self.operation as i32))?;
        // Either<UUID, String> uses the left branch for entity waypoints.
        write.write_bool(true)?;
        write.write_uuid(&self.waypoint.identifier)?;
        let icon = self.waypoint.icon.as_ref();
        let style = icon.and_then(|i| i.style).unwrap_or("minecraft:default");
        if style.contains(':') {
            write.write_string(style)?;
        } else {
            write.write_string(&format!("minecraft:{style}"))?;
        }
        let color = icon.and_then(|i| i.color);
        write.write_bool(color.is_some())?;
        if let Some(rgb) = color {
            write.write_all(&rgb.to_be_bytes()[1..])?;
        }
        match &self.waypoint.target {
            WaypointTarget::Position(pos) => {
                write.write_var_int(&VarInt(1))?;
                for coord in [pos.0.x, pos.0.y, pos.0.z] {
                    write.write_var_int(&VarInt(coord))?;
                }
            }
            WaypointTarget::Chunk { x, z } => {
                write.write_var_int(&VarInt(2))?;
                write.write_var_int(&VarInt(*x))?;
                write.write_var_int(&VarInt(*z))?;
            }
            WaypointTarget::Azimuth(angle) => {
                write.write_var_int(&VarInt(3))?;
                write.write_f32_be(*angle)?;
            }
            WaypointTarget::Empty => {
                write.write_var_int(&VarInt(0))?;
            }
        }

        Ok(())
    }
}

#[test]
fn waypoint_has_uuid_discriminator_rgb_and_varint_coordinates() {
    let packet = CWaypoint::add_position(
        Uuid::nil(),
        Some(WaypointIcon {
            style: None,
            color: Some(0x123456),
        }),
        BlockPos::new(-1, 64, 128),
    );
    let mut bytes = Vec::new();
    packet
        .write_packet_data(&mut bytes, &pumpkin_data::packet::CURRENT_MC_VERSION)
        .unwrap();
    assert_eq!(&bytes[..2], &[0, 1]);
    assert_eq!(
        &bytes[18..],
        b"\x11minecraft:default\x01\x12\x34\x56\x01\xff\xff\xff\xff\x0f\x40\x80\x01"
    );
}
