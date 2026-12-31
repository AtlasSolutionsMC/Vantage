mod contents;

use self::contents::{Component, Contents};
use super::loot_argument::{self, LootArgument};
use crate::command::{
    argument_builder::{
        ArgumentBuilder, LiteralArgumentBuilder, RequiredArgumentBuilder, argument, command,
        literal,
    },
    argument_types::{
        coordinates::block_pos::BlockPosArgumentType, core::integer::IntegerArgumentType,
        entity::EntityArgumentType, item::ItemStackArgumentType,
        item_predicate::ItemPredicateArgumentType,
    },
    context::command_context::CommandContext,
    errors::{
        command_syntax_error::CommandSyntaxError,
        error_types::{CommandErrorType, LiteralCommandErrorType},
    },
    node::{CommandExecutor, CommandExecutorResult, dispatcher::CommandDispatcher},
};
use crate::{block::entities::BlockEntity, entity::EntityBase, world::loot};
use pumpkin_data::{
    data_component_impl::EquipmentSlot, item_stack::ItemStack, slot_ranges::get_slot_range,
    translation::java,
};
use pumpkin_inventory::{Inventory, player::player_inventory::PlayerInventory};
use pumpkin_util::{
    PermissionLvl,
    math::position::BlockPos,
    permission::{Permission, PermissionDefault, PermissionRegistry},
    text::{TextComponent, hover::HoverEvent},
};
use serde_json::Value;
use std::sync::Arc;

const DESCRIPTION: &str = "Modifies items in block or entity inventories.";
const PERMISSION: &str = "minecraft:command.item";
const ENDER_CHEST_OFFSET: usize = 200;

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Block,
    Entity,
}
impl Kind {
    pub(super) const ALL: [Self; 2] = [Self::Block, Self::Entity];
    pub(super) fn node(
        self,
        name: &'static str,
        child: RequiredArgumentBuilder,
    ) -> LiteralArgumentBuilder {
        match self {
            Self::Block => literal("block").then(argument(name, BlockPosArgumentType).then(child)),
            Self::Entity => {
                literal("entity").then(argument(name, EntityArgumentType::Entities).then(child))
            }
        }
    }
    fn access(
        self,
        context: &CommandContext,
        name: &str,
    ) -> Result<Vec<Accessor>, CommandSyntaxError> {
        match self {
            Self::Entity => Ok(EntityArgumentType::get_entities(context, name)?
                .into_iter()
                .map(Accessor::Entity)
                .collect()),
            Self::Block => {
                let pos = BlockPosArgumentType::get_loaded_block_pos(context, name)?;
                let inventory = context
                    .world()
                    .get_block_entity(&pos)
                    .and_then(BlockEntity::get_inventory)
                    .ok_or_else(|| {
                        const SOURCE: CommandErrorType<3> = CommandErrorType::new(
                            java::COMMANDS_ITEM_SOURCE_NOT_A_CONTAINER,
                            java::COMMANDS_ITEM_SOURCE_NOT_A_CONTAINER,
                        );
                        const TARGET: CommandErrorType<3> = CommandErrorType::new(
                            java::COMMANDS_ITEM_TARGET_NOT_A_CONTAINER,
                            java::COMMANDS_ITEM_TARGET_NOT_A_CONTAINER,
                        );
                        let error = if name == "target" { &TARGET } else { &SOURCE };
                        error.create_without_context(
                            TextComponent::text(pos.0.x.to_string()),
                            TextComponent::text(pos.0.y.to_string()),
                            TextComponent::text(pos.0.z.to_string()),
                        )
                    })?;
                Ok(vec![Accessor::Block(pos, inventory)])
            }
        }
    }
}

enum Accessor {
    Block(BlockPos, Arc<dyn Inventory>),
    Entity(Arc<dyn EntityBase>),
}

const fn equipment(id: usize) -> Option<EquipmentSlot> {
    Some(match id {
        98 => EquipmentSlot::MAIN_HAND,
        99 => EquipmentSlot::OFF_HAND,
        100 => EquipmentSlot::FEET,
        101 => EquipmentSlot::LEGS,
        102 => EquipmentSlot::CHEST,
        103 => EquipmentSlot::HEAD,
        105 => EquipmentSlot::BODY,
        106 => EquipmentSlot::SADDLE,
        _ => return None,
    })
}

enum Slot<'a> {
    Inventory(&'a dyn Inventory, usize),
    Equipment(&'a dyn EntityBase, EquipmentSlot),
    Mob(&'a dyn EntityBase, usize),
    Nested(&'a mut Contents, usize),
}

impl Accessor {
    fn accepts(&self, id: usize, stack: &ItemStack) -> bool {
        let (Self::Entity(entity), Some(eq)) = (self, equipment(id)) else {
            return true;
        };
        if stack.is_empty()
            || eq == EquipmentSlot::MAIN_HAND
            || eq == EquipmentSlot::OFF_HAND
            || eq == EquipmentSlot::HEAD
        {
            return true;
        }
        entity.get_mob().map_or_else(
            || {
                crate::entity::mob::equipment::is_equippable_in_slot(
                    entity.get_entity().entity_type,
                    stack,
                    &eq,
                )
            },
            |mob| mob.is_equippable_in_slot(stack, &eq),
        )
    }

    fn slot(&self, id: usize) -> Option<Slot<'_>> {
        match self {
            Self::Block(_, inventory) => {
                (id < inventory.size()).then_some(Slot::Inventory(inventory.as_ref(), id))
            }
            Self::Entity(entity) => {
                if let Some(player) = entity.get_player() {
                    if let Some(index) = id.checked_sub(ENDER_CHEST_OFFSET) {
                        let chest = player.ender_chest_inventory();
                        return (index < chest.size())
                            .then_some(Slot::Inventory(chest.as_ref(), index));
                    }
                    let inv = player.inventory();
                    let index = if id < PlayerInventory::MAIN_SIZE {
                        id
                    } else {
                        inv.equipment_slot_index(&equipment(id)?)?
                    };
                    return Some(Slot::Inventory(inv.as_ref(), index));
                }
                if let Some(eq) = equipment(id) {
                    entity.get_living_entity()?;
                    Some(Slot::Equipment(entity.as_ref(), eq))
                } else {
                    entity.get_mob()?.inventory_slot(id)?;
                    Some(Slot::Mob(entity.as_ref(), id))
                }
            }
        }
    }
}

impl Slot<'_> {
    const fn appends_nonempty(&self) -> bool {
        match self {
            Self::Nested(Contents::Bundle(bundle), index) => *index == bundle.items.len(),
            Self::Nested(Contents::Projectiles(items), index) => *index == items.len(),
            _ => false,
        }
    }

    fn read(&self) -> ItemStack {
        match self {
            Self::Nested(contents, index) => contents
                .items()
                .get(*index)
                .cloned()
                .unwrap_or_else(|| ItemStack::EMPTY.clone()),
            Self::Inventory(inv, index) => inv.get_stack(*index),
            Self::Equipment(entity, eq) => entity.get_living_entity().map_or_else(
                || ItemStack::EMPTY.clone(),
                |living| {
                    living
                        .entity_equipment
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .get(eq)
                },
            ),
            Self::Mob(entity, id) => entity
                .get_mob()
                .and_then(|m| m.inventory_slot(*id))
                .unwrap_or_else(|| ItemStack::EMPTY.clone()),
        }
    }
    fn write(self, stack: ItemStack) -> bool {
        match self {
            Self::Nested(contents, index) => return contents.replace(index, stack),
            Self::Inventory(inv, index) => inv.set_stack(index, stack),
            Self::Equipment(entity, eq) => {
                let Some(living) = entity.get_living_entity() else {
                    return false;
                };
                living
                    .entity_equipment
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .put(&eq, stack.clone());
                living.send_equipment_changes(&[(eq, stack)]);
            }
            Self::Mob(entity, id) => {
                return entity
                    .get_mob()
                    .is_some_and(|m| m.set_inventory_slot(id, stack));
            }
        }
        true
    }
}

pub(super) fn slots(name: &'static str) -> RequiredArgumentBuilder {
    argument(name, LootArgument::Slots)
}

enum SlotSource {
    Range(&'static [usize]),
    Group(Vec<Self>),
    Limit(Box<Self>, usize),
    Filter(Box<Self>, Value),
    Contents(Box<Self>, Component),
}

impl SlotSource {
    fn get(context: &CommandContext, name: &str) -> Result<Self, CommandSyntaxError> {
        const INVALID: LiteralCommandErrorType =
            LiteralCommandErrorType::new("Unknown or invalid slot source");
        let mut budget = 4096;
        Self::resolve(
            context,
            context.get_argument::<Value>(name)?,
            0,
            &mut budget,
        )
        .ok_or_else(|| INVALID.create_without_context())
    }

    fn resolve(
        context: &CommandContext,
        value: &Value,
        depth: usize,
        budget: &mut usize,
    ) -> Option<Self> {
        // Both inline groups and references can expand; bound the entire expression, including cycles.
        if depth >= 32 {
            return None;
        }
        *budget = budget.checked_sub(1)?;
        if let Some(id) = value.as_str() {
            if let Some(ids) = get_slot_range(id) {
                return Some(Self::Range(ids));
            }
            let id = pumpkin_util::identifier::Identifier::parse(id).ok()?;
            let data = context
                .server()
                .datapack_manager
                .get_slot_source(&id.to_string())?;
            return Self::resolve(context, &data, depth + 1, budget);
        }
        let kind = if value.is_array() {
            "group"
        } else {
            value
                .get("type")?
                .as_str()?
                .trim_start_matches("minecraft:")
        };
        match kind {
            "empty" => Some(Self::Range(&[])),
            "slot_range" => {
                if value.get("source").is_some_and(|s| s != "container") {
                    return None;
                }
                Some(Self::Range(get_slot_range(value.get("slots")?.as_str()?)?))
            }
            "group" => {
                let terms = value
                    .as_array()
                    .or_else(|| value.get("terms")?.as_array())?;
                if terms.len() > *budget {
                    return None;
                }
                Some(Self::Group(
                    terms
                        .iter()
                        .map(|term| Self::resolve(context, term, depth + 1, budget))
                        .collect::<Option<_>>()?,
                ))
            }
            "limit_slots" | "filtered" | "contents" => {
                let inner = Box::new(Self::resolve(
                    context,
                    value.get("slot_source")?,
                    depth + 1,
                    budget,
                )?);
                if kind == "contents" {
                    Some(Self::Contents(
                        inner,
                        Component::parse(value.get("component")?.as_str()?)?,
                    ))
                } else if kind == "limit_slots" {
                    let limit = usize::try_from(value.get("limit")?.as_u64()?).ok()?;
                    (limit > 0).then_some(Self::Limit(inner, limit))
                } else {
                    Some(Self::Filter(
                        inner,
                        value.get("item_filter")?.as_object()?.clone().into(),
                    ))
                }
            }
            _ => None,
        }
    }

    fn visit(
        &self,
        access: &Accessor,
        grow: bool,
        visitor: &mut dyn FnMut(usize, Slot<'_>) -> bool,
    ) {
        match self {
            Self::Range(ids) => {
                for &id in *ids {
                    if let Some(slot) = access.slot(id) {
                        visitor(id, slot);
                    }
                }
            }
            Self::Group(terms) => {
                for term in terms {
                    term.visit(access, grow, visitor);
                }
            }
            Self::Limit(inner, limit) => {
                let mut remaining = *limit;
                inner.visit(access, grow, &mut |id, slot| {
                    if remaining == 0 {
                        return false;
                    }
                    remaining -= 1;
                    visitor(id, slot)
                });
            }
            Self::Filter(inner, filter) => inner.visit(access, grow, &mut |id, slot| {
                loot::item_matches(&slot.read(), filter) && visitor(id, slot)
            }),
            Self::Contents(inner, component) => inner.visit(access, false, &mut |id, slot| {
                component.visit(slot, grow, |nested| visitor(id, nested))
            }),
        }
    }
}

pub(super) fn count(
    context: &CommandContext,
    kind: Kind,
    items: bool,
) -> Result<Option<i32>, CommandSyntaxError> {
    let slots = SlotSource::get(context, "slots")?;
    let predicate = items
        .then(|| ItemPredicateArgumentType::get(context, "item_predicate"))
        .transpose()?;
    let mut total = 0i32;
    for target in kind.access(context, "source")? {
        slots.visit(&target, false, &mut |_, slot| {
            if let Some(test) = &predicate {
                let stack = slot.read();
                if test.test(&stack) {
                    total = total.wrapping_add(i32::from(stack.item_count));
                }
            } else {
                total = total.wrapping_add(1);
            }
            false
        });
    }
    Ok((total > 0).then_some(total))
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Replace,
    Fill,
    Override,
    Modify,
}
#[derive(Clone, Copy)]
struct Executor {
    target: Kind,
    mode: Mode,
    source: Option<Kind>,
}

fn invalid_slot(slots: &SlotSource, source: bool) -> CommandSyntaxError {
    const SOURCE: CommandErrorType<1> = CommandErrorType::new(
        java::COMMANDS_ITEM_SOURCE_NO_SUCH_SLOT,
        java::COMMANDS_ITEM_SOURCE_NO_SUCH_SLOT,
    );
    const TARGET: CommandErrorType<1> = CommandErrorType::new(
        java::COMMANDS_ITEM_TARGET_NO_SUCH_SLOT,
        java::COMMANDS_ITEM_TARGET_NO_SUCH_SLOT,
    );
    let error = if source { &SOURCE } else { &TARGET };
    let SlotSource::Range(slots) = slots else {
        const SRC: CommandErrorType<0> = CommandErrorType::new(
            java::COMMANDS_ITEM_SOURCE_NO_SUCH_SLOT_UNNAMED,
            java::COMMANDS_ITEM_SOURCE_NO_SUCH_SLOT_UNNAMED,
        );
        const DEST: CommandErrorType<0> = CommandErrorType::new(
            java::COMMANDS_ITEM_TARGET_NO_SUCH_SLOT_UNNAMED,
            java::COMMANDS_ITEM_TARGET_NO_SUCH_SLOT_UNNAMED,
        );
        return if source {
            SRC.create_without_context()
        } else {
            DEST.create_without_context()
        };
    };
    let name = pumpkin_data::slot_ranges::SLOT_RANGES
        .iter()
        .find(|(_, ids)| ids == slots)
        .map_or("", |(name, _)| *name);
    error.create_without_context(TextComponent::text(name))
}

impl Executor {
    fn source_items(
        self,
        context: &CommandContext,
        modify: &impl Fn(ItemStack) -> ItemStack,
    ) -> Result<(Vec<ItemStack>, Option<TextComponent>), CommandSyntaxError> {
        let mut items = Vec::new();
        let mut known = None;
        if let Some(source) = self.source {
            let source_slots = SlotSource::get(context, "sourceSlots")?;
            // Snapshot all source stacks before writing overlapping target slots.
            for access in source.access(context, "source")? {
                source_slots.visit(&access, false, &mut |_, slot| {
                    items.push(modify(slot.read()));
                    false
                });
            }
            if items.is_empty() && self.mode != Mode::Override {
                return Err(invalid_slot(&source_slots, true));
            }
        } else if self.mode != Mode::Modify {
            let mut stack = ItemStackArgumentType::get(context, "item")?;
            let count = if context.arguments.contains_key("count") {
                IntegerArgumentType::get(context, "count")?
            } else {
                1
            };
            stack.item_count = count as u8;
            known = Some(
                TextComponent::wrap_in_square_brackets(stack.translated_name()).hover_event(
                    HoverEvent::ShowItem {
                        id: stack.item.registry_key.to_string().into(),
                        count: Some(count),
                        components: None,
                    },
                ),
            );
            items.push(stack);
        }
        Ok((items, known))
    }

    fn set_items(
        self,
        target: &Accessor,
        slots: &SlotSource,
        items: &[ItemStack],
        modify: &impl Fn(ItemStack) -> ItemStack,
        applicable: &mut bool,
    ) -> i32 {
        let mut changed = 0;
        let mut next = 0;
        let mut equipment_changes = Vec::new();
        let player = match target {
            Accessor::Entity(entity) => entity.get_player(),
            Accessor::Block(..) => None,
        };
        slots.visit(target, self.mode != Mode::Modify, &mut |id, slot| {
            let append_nonempty = slot.appends_nonempty();
            if append_nonempty {
                let index = (next..items.len())
                    .find(|&i| !items[i].is_empty())
                    .or_else(|| {
                        (self.mode == Mode::Fill)
                            .then(|| items.iter().position(|s| !s.is_empty()))
                            .flatten()
                    });
                let Some(index) = index else {
                    return false;
                };
                next = index;
            }
            let value = match self.mode {
                Mode::Modify => modify(slot.read()),
                Mode::Override => items
                    .get(next)
                    .cloned()
                    .unwrap_or_else(|| ItemStack::EMPTY.clone()),
                Mode::Fill => items[next].clone(),
                Mode::Replace => {
                    let Some(value) = items.get(next) else {
                        return false;
                    };
                    value.clone()
                }
            };
            *applicable = true;
            let accepted = matches!(slot, Slot::Nested(..)) || target.accepts(id, &value);
            let written = accepted && slot.write(value);
            if written || !append_nonempty {
                next += 1;
                if self.mode == Mode::Fill && next == items.len() {
                    next = 0;
                }
            }
            if !written {
                return false;
            }
            if let Some(player) = player {
                let eq = if id == usize::from(player.inventory().get_selected_slot()) {
                    Some(EquipmentSlot::MAIN_HAND)
                } else {
                    equipment(id)
                };
                if let Some(eq) = eq
                    && !equipment_changes.iter().any(|(slot, _)| *slot == eq)
                {
                    equipment_changes.push((eq, id));
                }
            }
            changed += 1;
            true
        });
        if changed > 0
            && let Some(player) = player
        {
            player.sync_inventory_to_client();
            if !equipment_changes.is_empty() {
                let equipment = equipment_changes
                    .into_iter()
                    .filter_map(|(eq, id)| Some((eq, target.slot(id)?.read())))
                    .collect::<Vec<_>>();
                player.living_entity.send_equipment_changes(&equipment);
            }
        }
        changed
    }

    fn feedback(
        self,
        context: &CommandContext,
        last: &Accessor,
        changed: i32,
        recipients: usize,
        known: Option<TextComponent>,
    ) {
        let number = TextComponent::text(changed.to_string());
        let modifying = self.mode == Mode::Modify;
        let (key, mut args) = match last {
            Accessor::Block(pos, _) => {
                let key = if modifying {
                    java::COMMANDS_ITEM_BLOCK_MODIFY_SUCCESS
                } else if known.is_some() {
                    java::COMMANDS_ITEM_BLOCK_REPLACE_SUCCESS_KNOWN_ITEM
                } else {
                    java::COMMANDS_ITEM_BLOCK_REPLACE_SUCCESS
                };
                (
                    key,
                    vec![
                        number,
                        TextComponent::text(pos.0.x.to_string()),
                        TextComponent::text(pos.0.y.to_string()),
                        TextComponent::text(pos.0.z.to_string()),
                    ],
                )
            }
            Accessor::Entity(entity) if recipients == 1 => {
                let key = if modifying {
                    java::COMMANDS_ITEM_ENTITY_MODIFY_SUCCESS_SINGLE
                } else if known.is_some() {
                    java::COMMANDS_ITEM_ENTITY_REPLACE_SUCCESS_SINGLE_KNOWN_ITEM
                } else {
                    java::COMMANDS_ITEM_ENTITY_REPLACE_SUCCESS_SINGLE
                };
                (key, vec![number, entity.get_display_name()])
            }
            Accessor::Entity(_) => {
                let key = if modifying {
                    java::COMMANDS_ITEM_ENTITY_MODIFY_SUCCESS_MULTIPLE
                } else if known.is_some() {
                    java::COMMANDS_ITEM_ENTITY_REPLACE_SUCCESS_MULTIPLE_KNOWN_ITEM
                } else {
                    java::COMMANDS_ITEM_ENTITY_REPLACE_SUCCESS_MULTIPLE
                };
                (key, vec![TextComponent::text(recipients.to_string())])
            }
        };
        args.extend(known);
        context
            .source
            .send_feedback(TextComponent::translate(key, args), true);
    }
}

impl CommandExecutor for Executor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = self.target.access(context, "target")?;
        let target_slots = SlotSource::get(context, "slots")?;
        let functions = context
            .arguments
            .contains_key("modifier")
            .then(|| loot_argument::modifier(context))
            .transpose()?;
        let params = loot_argument::params(&context.source);
        let modify = |stack: ItemStack| {
            let Some(functions) = &functions else {
                return stack;
            };
            let mut rng = context
                .world()
                .random
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            loot::modify_item(stack, functions, &params, &mut *rng)
        };
        let (items, known) = self.source_items(context, &modify)?;
        let mut changed = 0;
        let mut applicable = false;
        let mut recipients = 0;
        let mut last = None;
        for target in &targets {
            let count = self.set_items(target, &target_slots, &items, &modify, &mut applicable);
            if count > 0 {
                changed += count;
                recipients += 1;
                last = Some(target);
            }
        }
        let Some(last) = last else {
            const NO_CHANGES: CommandErrorType<0> = CommandErrorType::new(
                java::COMMANDS_ITEM_TARGET_NO_CHANGES,
                java::COMMANDS_ITEM_TARGET_NO_CHANGES,
            );
            const KNOWN: CommandErrorType<1> = CommandErrorType::new(
                java::COMMANDS_ITEM_TARGET_NO_CHANGED_KNOWN_ITEM,
                java::COMMANDS_ITEM_TARGET_NO_CHANGED_KNOWN_ITEM,
            );
            if !applicable {
                return Err(invalid_slot(&target_slots, false));
            }
            return Err(known.map_or_else(
                || NO_CHANGES.create_without_context(),
                |item| KNOWN.create_without_context(item),
            ));
        };
        self.feedback(context, last, changed, recipients, known);
        Ok(changed)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));
    let mut root = command("item", DESCRIPTION).requires(PERMISSION);
    for (name, mode) in [
        ("replace", Mode::Replace),
        ("fill", Mode::Fill),
        ("override", Mode::Override),
        ("modify", Mode::Modify),
    ] {
        let mut branch = literal(name);
        for target in Kind::ALL {
            let executor = Executor {
                target,
                mode,
                source: None,
            };
            let mut node = slots("slots");
            if mode == Mode::Modify {
                node = node.then(argument("modifier", LootArgument::Modifier).executes(executor));
            } else {
                let mut from = literal("from");
                for source in Kind::ALL {
                    let copy = Executor {
                        source: Some(source),
                        ..executor
                    };
                    from = from.then(
                        source.node(
                            "source",
                            slots("sourceSlots")
                                .executes(copy)
                                .then(argument("modifier", LootArgument::Modifier).executes(copy)),
                        ),
                    );
                }
                node = node.then(from).then(
                    literal("with").then(
                        argument("item", ItemStackArgumentType)
                            .executes(executor)
                            .then(
                                argument("count", IntegerArgumentType::new(1, 99))
                                    .executes(executor),
                            ),
                    ),
                );
            }
            branch = branch.then(target.node("target", node));
        }
        root = root.then(branch);
    }
    dispatcher.register(root);
}
