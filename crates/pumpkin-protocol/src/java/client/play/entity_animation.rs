use crate::ClientPacket;
use crate::VarInt;
use crate::ser::NetworkWriteExt;
use pumpkin_data::data_component_impl::{SwingAnimationImpl, SwingAnimationType};
use pumpkin_data::packet::clientbound::play::{ANIMATE, SWING_ANIMATION};
use pumpkin_macros::java_packet;
use pumpkin_util::version::JavaMinecraftVersion;

/// Triggers a specific animation for an entity that is visible to the client.
///
/// This is primarily used for player-driven animations like swinging an arm
/// or showing damage, but it can apply to other entities as well.
#[java_packet(ANIMATE)]
pub struct CEntityAnimation {
    /// The Entity ID of the entity performing the animation.
    pub entity_id: VarInt,
    /// The ID of the animation to play.
    /// See the table below for standard values.
    pub animation: u8,
}

impl CEntityAnimation {
    #[must_use]
    pub const fn new(entity_id: VarInt, animation: Animation) -> Self {
        Self {
            entity_id,
            animation: animation as u8,
        }
    }
}

impl ClientPacket for CEntityAnimation {
    fn write_packet_data(
        &self,
        mut write: impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), crate::ser::WritingError> {
        write.write_var_int(&self.entity_id)?;
        // 26.3 moved the swings into their own packet and renumbered the remaining animations
        let animation = if *version >= JavaMinecraftVersion::V_26_3 {
            match self.animation {
                2 => 0, // Leave bed
                4 => 1, // Critical effect
                5 => 2, // Magic critical effect
                other => other,
            }
        } else {
            self.animation
        };
        write.write_u8(animation)?;
        Ok(())
    }
}

/// Plays the swing animation of an entity's hand.
///
/// Up to 26.2 this was an animation of [`CEntityAnimation`], since 26.3 it is its own packet that
/// also carries the swing animation of the held item.
pub struct CSwingArm {
    pub entity_id: VarInt,
    pub off_hand: bool,
    pub animation: SwingAnimationImpl,
}

impl CSwingArm {
    #[must_use]
    pub const fn new(entity_id: VarInt, off_hand: bool) -> Self {
        Self {
            entity_id,
            off_hand,
            animation: SwingAnimationImpl::DEFAULT,
        }
    }
}

impl crate::packet::MultiVersionJavaPacket for CSwingArm {
    fn to_id(version: JavaMinecraftVersion) -> i32 {
        if version >= JavaMinecraftVersion::V_26_3 {
            SWING_ANIMATION.to_id(version)
        } else {
            ANIMATE.to_id(version)
        }
    }
}

impl ClientPacket for CSwingArm {
    fn write_packet_data(
        &self,
        mut write: impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), crate::ser::WritingError> {
        write.write_var_int(&self.entity_id)?;
        if *version >= JavaMinecraftVersion::V_26_3 {
            write.write_var_int(&VarInt(i32::from(self.off_hand)))?;
            // SwingAnimationType uses explicit network IDs, not the Rust discriminants.
            let id = match self.animation.animation_type {
                SwingAnimationType::None => 0,
                SwingAnimationType::Whack => 1,
                SwingAnimationType::Stab => 2,
            };
            write.write_var_int(&VarInt(id))?;
            write.write_var_int(&VarInt(self.animation.duration))?;
        } else if self.off_hand {
            write.write_u8(Animation::SwingOffhand as u8)?;
        } else {
            write.write_u8(Animation::SwingMainArm as u8)?;
        }
        Ok(())
    }
}

#[test]
fn swing_custom_duration_uses_time_and_animation_wire_ids() {
    let mut swing = CSwingArm::new(1.into(), true);
    swing.animation = SwingAnimationImpl {
        animation_type: SwingAnimationType::Stab,
        duration: 130,
    };
    let mut out = Vec::new();
    swing
        .write_packet_data(&mut out, &pumpkin_data::packet::CURRENT_MC_VERSION)
        .unwrap();
    assert_eq!(out, [1, 1, 2, 0x82, 1]);
}

#[derive(Debug)]
pub enum Animation {
    SwingMainArm,
    LeaveBed = 2,
    SwingOffhand,
    CriticalEffect,
    MagicCriticaleffect,
}
