use std::sync::Arc;

use pumpkin_data::translation;
use pumpkin_data::{
    Block, game_event::PositionSourceType, item_stack::ItemStack, packet::CURRENT_MC_VERSION,
    particle::Particle,
};
use pumpkin_nbt::{NbtCompound, tag::NbtTag};
use pumpkin_protocol::codec::item_stack_seralizer::ItemStackSerializer;
use pumpkin_protocol::codec::var_int::VarInt;
use pumpkin_protocol::java::client::play::CParticle;
use pumpkin_util::PermissionLvl;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;
use pumpkin_world::block::BlockStateCodec;

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::coordinates::vec3::Vec3ArgumentType;
use crate::command::argument_types::core::float::FloatArgumentType;
use crate::command::argument_types::core::integer::IntegerArgumentType;
use crate::command::argument_types::entity::EntityArgumentType;
use crate::command::argument_types::particle::{ParticleArgument, ParticleArgumentType};
use crate::command::context::command_context::CommandContext;
use crate::command::context::command_source::CommandSource;
use crate::command::errors::command_syntax_error::CommandSyntaxError;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::entity::player::Player;

const DESCRIPTION: &str = "Creates particles in the world.";
const PERMISSION: &str = "minecraft:command.particle";

const ERROR_FAILED: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_PARTICLE_FAILED,
    translation::java::COMMANDS_PARTICLE_FAILED,
);

fn color(tag: &NbtTag, alpha: bool) -> Option<[u8; 4]> {
    if let Some(color) = tag.as_numeric_int() {
        return Some(color.to_be_bytes());
    }
    let channel = |v: &NbtTag| Some((v.as_numeric_float()?.clamp(0.0, 1.0) * 255.0).floor() as u8);
    let (r, g, b, a) = match tag.extract_list()? {
        [r, g, b] if !alpha => (r, g, b, 255),
        [r, g, b, a] if alpha => (r, g, b, channel(a)?),
        _ => return None,
    };
    Some([a, channel(r)?, channel(g)?, channel(b)?])
}

fn vibration(options: &NbtCompound, data: &mut Vec<u8>) -> Option<()> {
    let destination = options.get_compound("destination")?;
    if !matches!(destination.get_string("type")?, "block" | "minecraft:block") {
        return None;
    }
    let pos = match destination.get("pos")? {
        NbtTag::List(coords) => {
            let [x, y, z] = coords.as_slice() else {
                return None;
            };
            BlockPos::new(
                x.as_numeric_int()?,
                y.as_numeric_int()?,
                z.as_numeric_int()?,
            )
        }
        tag => {
            let &[x, y, z] = tag.extract_int_array()? else {
                return None;
            };
            BlockPos::new(x, y, z)
        }
    };
    VarInt(PositionSourceType::Block.to_id())
        .encode(data)
        .ok()?;
    data.extend(pos.as_long().to_be_bytes());
    VarInt(options.get_numeric_int("arrival_in_ticks")?)
        .encode(data)
        .ok()
}

fn particle_options(particle: Particle, options: &NbtCompound) -> Option<Vec<u8>> {
    if options.child_tags.is_empty() || particle.option_fields().is_empty() {
        return particle.default_options().map(<[u8]>::to_vec);
    }
    let float = |name: &str| options.get_numeric_float(name).filter(|n| n.is_finite());
    let optional = |name: &str, default: f32| {
        if options.get(name).is_some() {
            float(name)
        } else {
            Some(default)
        }
    };
    let mut data = Vec::new();
    match particle {
        Particle::Dust | Particle::DustColorTransition => {
            const MIN_SCALE: f32 = 0.01;
            const MAX_SCALE: f32 = 4.0;
            if particle == Particle::Dust {
                data.extend(color(options.get("color")?, false)?);
            } else {
                data.extend(color(options.get("from_color")?, false)?);
                data.extend(color(options.get("to_color")?, false)?);
            }
            let scale = float("scale").filter(|v| (MIN_SCALE..=MAX_SCALE).contains(v))?;
            data.extend(scale.to_be_bytes());
        }
        Particle::EntityEffect | Particle::TintedLeaves | Particle::Flash => {
            data.extend(color(options.get("color")?, true)?);
        }
        Particle::Effect | Particle::InstantEffect | Particle::DragonBreath => {
            if particle != Particle::DragonBreath {
                data.extend(match options.get("color") {
                    Some(tag) => color(tag, false)?,
                    None => [255; 4],
                });
            }
            data.extend(optional("power", 1.0)?.to_be_bytes());
        }
        Particle::Geyser | Particle::GeyserPlume | Particle::GeyserBase | Particle::GeyserPoof => {
            data.extend(
                options
                    .get_numeric_int("water_blocks")
                    .filter(|v| *v > 0)?
                    .to_be_bytes(),
            );
            if matches!(particle, Particle::GeyserBase | Particle::GeyserPoof) {
                data.extend(float("burst_impulse_base")?.to_be_bytes());
            }
        }
        Particle::SculkCharge => data.extend(float("roll")?.to_be_bytes()),
        Particle::CurrentDown => data.extend(float("radius").filter(|v| *v >= 0.0)?.to_be_bytes()),
        Particle::BubbleColumnUp => data.extend(
            optional("pop_chance", 0.0)
                .filter(|v| (0.0..=1.0).contains(v))?
                .to_be_bytes(),
        ),
        Particle::Shriek => VarInt(options.get_numeric_int("delay")?)
            .encode(&mut data)
            .ok()?,
        Particle::Trail => {
            let [x, y, z] = options.get_list("target")? else {
                return None;
            };
            for value in [x, y, z] {
                data.extend(
                    value
                        .as_numeric_double()
                        .filter(|v| v.is_finite())?
                        .to_be_bytes(),
                );
            }
            data.extend(color(options.get("color")?, false)?);
            VarInt(options.get_numeric_int("duration").filter(|v| *v > 0)?)
                .encode(&mut data)
                .ok()?;
        }
        Particle::Vibration => vibration(options, &mut data)?,
        Particle::Item => {
            let stack = ItemStack::read_item_stack_template(options.get("item")?)?;
            ItemStackSerializer::from(stack)
                .write_template_with_version(&mut data, &CURRENT_MC_VERSION)
                .ok()?;
        }
        Particle::Block
        | Particle::BlockMarker
        | Particle::BlockCrumble
        | Particle::FallingDust
        | Particle::DustPillar => {
            let state = options.get("block_state")?;
            let id = if let Some(name) = state.extract_string() {
                Block::from_name(name)?.default_state.id
            } else {
                BlockStateCodec::state_from_nbt(state.extract_compound()?)?
            };
            VarInt(i32::from(id.as_u16())).encode(&mut data).ok()?;
        }
        _ => return None,
    }
    Some(data)
}

#[allow(clippy::too_many_arguments)]
fn send_particles(
    source: &CommandSource,
    argument: &ParticleArgument,
    pos: Vector3<f64>,
    delta: Vector3<f64>,
    speed: f32,
    count: i32,
    force: bool,
    viewers: Option<Vec<Arc<Player>>>,
) -> Result<i32, CommandSyntaxError> {
    const INVALID: CommandErrorType<1> = CommandErrorType::new(
        translation::java::PARTICLE_INVALIDOPTIONS,
        translation::java::PARTICLE_INVALIDOPTIONS,
    );
    let particle = argument.particle;
    let options = particle_options(particle, &argument.options)
        .ok_or_else(|| INVALID.create_without_context(TextComponent::text(particle.to_name())))?;
    let world = source.world().clone();
    let players: Vec<Arc<Player>> = viewers.unwrap_or_else(|| world.players.load().to_vec());

    let offset = Vector3::new(delta.x as f32, delta.y as f32, delta.z as f32);
    let packet = CParticle::new(
        force,
        false,
        pos,
        offset,
        speed,
        count,
        VarInt(i32::from(particle.to_id())),
        &options,
    );

    let max_dist_sq = if force { 512.0 * 512.0 } else { 32.0 * 32.0 };
    let mut sent_count = 0;

    for player in &players {
        if !Arc::ptr_eq(&player.world(), &world) {
            continue;
        }
        let player_pos = player.position();
        let dx = player_pos.x - pos.x;
        let dy = player_pos.y - pos.y;
        let dz = player_pos.z - pos.z;
        let dist_sq = dx * dx + dy * dy + dz * dz;
        if dist_sq <= max_dist_sq {
            player.try_send_client_packet(&packet);
            sent_count += 1;
        }
    }

    if sent_count == 0 {
        return Err(ERROR_FAILED.create_without_context());
    }

    let particle_name = format!("minecraft:{}", particle.to_name());
    source.send_feedback(
        TextComponent::translate_cross(
            translation::java::COMMANDS_PARTICLE_SUCCESS,
            translation::java::COMMANDS_PARTICLE_SUCCESS,
            [TextComponent::text(particle_name)],
        ),
        true,
    );

    Ok(sent_count)
}

#[derive(Clone, Copy)]
enum ParticleMode {
    Simple,
    WithPos,
    Full { force: bool, has_viewers: bool },
}

struct ParticleExecutor {
    mode: ParticleMode,
}

impl CommandExecutor for ParticleExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let particle = context.get_argument::<ParticleArgument>("name")?;

        match self.mode {
            ParticleMode::Simple => {
                let pos = context.source.position;
                send_particles(
                    &context.source,
                    particle,
                    pos,
                    Vector3::new(0.0, 0.0, 0.0),
                    0.0,
                    0,
                    false,
                    None,
                )
            }
            ParticleMode::WithPos => {
                let pos = Vec3ArgumentType::get_vector3(context, "pos")?;
                send_particles(
                    &context.source,
                    particle,
                    pos,
                    Vector3::new(0.0, 0.0, 0.0),
                    0.0,
                    0,
                    false,
                    None,
                )
            }
            ParticleMode::Full { force, has_viewers } => {
                let pos = Vec3ArgumentType::get_vector3(context, "pos")?;
                let delta = Vec3ArgumentType::get_vector3(context, "delta")?;
                let speed = FloatArgumentType::get(context, "speed")?;
                let count = IntegerArgumentType::get(context, "count")?;
                let viewers = if has_viewers {
                    Some(EntityArgumentType::get_players(context, "viewers")?)
                } else {
                    None
                };

                send_particles(
                    &context.source,
                    particle,
                    pos,
                    delta,
                    speed,
                    count,
                    force,
                    viewers,
                )
            }
        }
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    dispatcher.register(
        command("particle", DESCRIPTION).requires(PERMISSION).then(
            argument("name", ParticleArgumentType)
                .executes(ParticleExecutor {
                    mode: ParticleMode::Simple,
                })
                .then(
                    argument("pos", Vec3ArgumentType::Default)
                        .executes(ParticleExecutor {
                            mode: ParticleMode::WithPos,
                        })
                        .then(
                            argument("delta", Vec3ArgumentType::Uncorrected).then(
                                argument("speed", FloatArgumentType::with_min(0.0)).then(
                                    argument("count", IntegerArgumentType::with_min(0))
                                        .executes(ParticleExecutor {
                                            mode: ParticleMode::Full {
                                                force: false,
                                                has_viewers: false,
                                            },
                                        })
                                        .then(
                                            literal("force")
                                                .executes(ParticleExecutor {
                                                    mode: ParticleMode::Full {
                                                        force: true,
                                                        has_viewers: false,
                                                    },
                                                })
                                                .then(
                                                    argument(
                                                        "viewers",
                                                        EntityArgumentType::Players,
                                                    )
                                                    .executes(ParticleExecutor {
                                                        mode: ParticleMode::Full {
                                                            force: true,
                                                            has_viewers: true,
                                                        },
                                                    }),
                                                ),
                                        )
                                        .then(
                                            literal("normal")
                                                .executes(ParticleExecutor {
                                                    mode: ParticleMode::Full {
                                                        force: false,
                                                        has_viewers: false,
                                                    },
                                                })
                                                .then(
                                                    argument(
                                                        "viewers",
                                                        EntityArgumentType::Players,
                                                    )
                                                    .executes(ParticleExecutor {
                                                        mode: ParticleMode::Full {
                                                            force: false,
                                                            has_viewers: true,
                                                        },
                                                    }),
                                                ),
                                        ),
                                ),
                            ),
                        ),
                ),
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{
        argument_types::argument_type::ArgumentType, string_reader::StringReader,
    };

    #[test]
    fn dust_transition_encodes_argb_then_scale_and_preserves_the_position() {
        let mut input = StringReader::new(
            "dust_color_transition{from_color:[1f,0.5f,0f],to_color:255,scale:1.5f} ~ ~ ~",
        );
        let mut value =
            ArgumentType::<CommandSource>::parse(&ParticleArgumentType, &mut input).unwrap();
        assert_eq!(&input.string()[input.cursor()..], " ~ ~ ~");
        assert_eq!(
            particle_options(value.particle, &value.options).unwrap(),
            [255, 255, 127, 0, 0, 0, 0, 255, 63, 192, 0, 0]
        );
        value.options.put_float("scale", 4.01);
        assert!(particle_options(value.particle, &value.options).is_none());
    }
}
