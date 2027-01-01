use crate::{
    argument_types::{
        FromStringReader,
        item::{ERROR_EXPECTED_COMPONENT, ERROR_MALFORMED_COMPONENT, read_component_type},
    },
    snbt::SnbtParser,
};
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::tag::{RegistryKey, get_tag_ids};
use pumpkin_data::translation;
use pumpkin_data::{
    data_component::DataComponent,
    data_component_impl::{CustomDataImpl, DamageImpl, DataComponentImpl, read_data},
    item::Item,
};
use pumpkin_nbt::{
    NbtCompound,
    tag::{NbtTag, compare_compound},
};
use pumpkin_util::identifier::Identifier;
use pumpkin_util::text::TextComponent;
use std::{ops::RangeInclusive, sync::Arc};

use crate::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use crate::context::command_context::CommandContext;
use crate::errors::command_syntax_error::CommandSyntaxError;
use crate::errors::error_types::CommandErrorType;
use crate::string_reader::StringReader;
use crate::suggestion::suggestions::{Suggestions, SuggestionsBuilder};

pub const ERROR_UNKNOWN_ITEM: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENT_ITEM_ID_INVALID,
    translation::java::ARGUMENT_ITEM_ID_INVALID,
);

pub const ERROR_UNKNOWN_TAG: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENTS_ITEM_TAG_UNKNOWN,
    translation::java::ARGUMENTS_ITEM_TAG_UNKNOWN,
);

#[derive(Clone)]
pub enum ItemPredicate {
    Item(&'static Item),
    Tag(Vec<u16>),
    Any,
    Components(Box<Self>, Vec<Vec<ComponentCheck>>),
}

#[derive(Clone)]
pub struct ComponentCheck {
    negated: bool,
    check: ComponentMatch,
}

#[derive(Clone)]
enum ComponentMatch {
    Count(RangeInclusive<i32>),
    CustomData(NbtCompound),
    Damage {
        damage: RangeInclusive<i32>,
        durability: RangeInclusive<i32>,
    },
    Component(DataComponent, Option<Arc<dyn DataComponentImpl>>),
}

// The item predicate codec accepts a single number or a compound with optional bounds.
fn int_range(value: Option<&NbtTag>) -> Option<RangeInclusive<i32>> {
    let Some(value) = value else {
        return Some(i32::MIN..=i32::MAX);
    };
    if let Some(exact) = value.as_numeric_int() {
        return Some(exact..=exact);
    }
    let bounds = value.extract_compound()?;
    let min = bounds
        .get("min")
        .map_or(Some(i32::MIN), NbtTag::as_numeric_int)?;
    let max = bounds
        .get("max")
        .map_or(Some(i32::MAX), NbtTag::as_numeric_int)?;
    (min <= max).then_some(min..=max)
}

impl ComponentMatch {
    fn predicate(name: &Identifier, tag: &NbtTag) -> Option<Self> {
        if name == &Identifier::vanilla_static("count") {
            return Some(Self::Count(int_range(Some(tag))?));
        }
        let fields = tag.extract_compound()?;
        match DataComponent::try_from_name(&name.to_string())? {
            DataComponent::CustomData => Some(Self::CustomData(fields.clone())),
            DataComponent::Damage => Some(Self::Damage {
                damage: int_range(fields.get("damage"))?,
                durability: int_range(fields.get("durability"))?,
            }),
            _ => None,
        }
    }
}

impl ComponentCheck {
    fn parse(reader: &mut StringReader) -> Result<Self, CommandSyntaxError> {
        let negated = reader.peek() == Some('!');
        if negated {
            reader.skip();
        }
        let start = reader.cursor();
        let name = Identifier::from_reader(reader)?;
        reader.skip_whitespace();
        let count = name == Identifier::vanilla_static("count");
        let check = if reader.peek() == Some('~') || (count && reader.peek() == Some('=')) {
            const MALFORMED: CommandErrorType<2> = CommandErrorType::new(
                translation::java::ARGUMENTS_ITEM_PREDICATE_MALFORMED,
                translation::java::ARGUMENTS_ITEM_PREDICATE_MALFORMED,
            );
            reader.skip();
            reader.skip_whitespace();
            let from = reader.cursor();
            let value = SnbtParser::parse_for_commands(reader)?;
            ComponentMatch::predicate(&name, &value).ok_or_else(|| {
                MALFORMED.create(
                    reader,
                    TextComponent::text(name.to_string()),
                    TextComponent::text(reader.string()[from..reader.cursor()].to_owned()),
                )
            })?
        } else if count {
            ComponentMatch::Count(i32::MIN..=i32::MAX)
        } else {
            reader.set_cursor(start);
            let component = read_component_type(reader)?;
            reader.skip_whitespace();
            let expected = if reader.peek() == Some('=') {
                reader.skip();
                reader.skip_whitespace();
                let from = reader.cursor();
                let value = SnbtParser::parse_for_commands(reader)?;
                let parsed = read_data(component, &value).ok_or_else(|| {
                    ERROR_MALFORMED_COMPONENT.create(
                        reader,
                        TextComponent::text(component.to_name()),
                        TextComponent::text(reader.string()[from..reader.cursor()].to_owned()),
                    )
                })?;
                Some(Arc::from(parsed))
            } else {
                None
            };
            ComponentMatch::Component(component, expected)
        };
        Ok(Self { negated, check })
    }

    fn matches(&self, stack: &ItemStack) -> bool {
        let matches = match &self.check {
            ComponentMatch::Count(range) => range.contains(&i32::from(stack.item_count)),
            ComponentMatch::CustomData(expected) => stack
                .get_data_component::<CustomDataImpl>()
                .is_some_and(|actual| compare_compound(expected, &actual.data)),
            ComponentMatch::Damage { damage, durability } => stack
                .get_data_component::<DamageImpl>()
                .is_some_and(|actual| {
                    let remaining = stack
                        .get_max_damage()
                        .unwrap_or(0)
                        .wrapping_sub(actual.damage);
                    damage.contains(&actual.damage) && durability.contains(&remaining)
                }),
            ComponentMatch::Component(id, expected) => stack
                .get_data_component_by_id(*id)
                .is_some_and(|actual| expected.as_ref().is_none_or(|v| v.equal(actual))),
        };
        matches != self.negated
    }
}

impl ItemPredicate {
    #[must_use]
    pub fn test(&self, stack: &ItemStack) -> bool {
        match self {
            Self::Any => true,
            Self::Item(item) => stack.get_item().id == item.id,
            Self::Tag(tag) => tag.contains(&stack.get_item().id),
            Self::Components(base, groups) => {
                base.test(stack)
                    && groups
                        .iter()
                        .all(|group| group.iter().any(|check| check.matches(stack)))
            }
        }
    }

    fn with_components(self, reader: &mut StringReader) -> Result<Self, CommandSyntaxError> {
        if reader.peek() != Some('[') {
            return Ok(self);
        }
        reader.skip();
        reader.skip_whitespace();
        let mut groups = Vec::new();
        while reader.peek() != Some(']') {
            let mut group = Vec::new();
            loop {
                if !reader.can_read_char() {
                    return Err(ERROR_EXPECTED_COMPONENT.create(reader));
                }
                group.push(ComponentCheck::parse(reader)?);
                reader.skip_whitespace();
                if reader.peek() != Some('|') {
                    break;
                }
                reader.skip();
                reader.skip_whitespace();
            }
            groups.push(group);
            if reader.peek() != Some(',') {
                break;
            }
            reader.skip();
            reader.skip_whitespace();
        }
        reader.expect(']')?;
        Ok(Self::Components(Box::new(self), groups))
    }
}

pub struct ItemPredicateArgumentType;

impl<S: crate::source::CommandSource> ArgumentType<S> for ItemPredicateArgumentType {
    type Item = ItemPredicate;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        if reader.peek() == Some('#') {
            reader.skip();
            let start = reader.cursor();
            while let Some(c) = reader.peek() {
                if c.is_alphanumeric() || c == '_' || c == ':' || c == '/' || c == '.' || c == '-' {
                    reader.skip();
                } else {
                    break;
                }
            }
            let tag_str = &reader.string()[start..reader.cursor()];
            let normalized = if tag_str.contains(':') {
                tag_str.to_string()
            } else {
                format!("minecraft:{tag_str}")
            };
            let stripped = normalized.strip_prefix("minecraft:").unwrap_or(&normalized);

            let tag_ids = get_tag_ids(RegistryKey::Item, &normalized)
                .or_else(|| get_tag_ids(RegistryKey::Item, stripped));

            let items = match tag_ids {
                Some(ids) => ids.to_vec(),
                None => {
                    return Err(ERROR_UNKNOWN_TAG.create(reader, TextComponent::text(normalized)));
                }
            };

            ItemPredicate::Tag(items).with_components(reader)
        } else {
            let start = reader.cursor();
            while let Some(c) = reader.peek() {
                if c.is_alphanumeric()
                    || c == '_'
                    || c == ':'
                    || c == '/'
                    || c == '.'
                    || c == '-'
                    || c == '*'
                {
                    reader.skip();
                } else {
                    break;
                }
            }
            let item_str = &reader.string()[start..reader.cursor()];
            if item_str == "*" {
                return ItemPredicate::Any.with_components(reader);
            }

            let normalized = if item_str.contains(':') {
                item_str.to_string()
            } else {
                format!("minecraft:{item_str}")
            };
            let stripped = normalized.strip_prefix("minecraft:").unwrap_or(&normalized);

            let item = Item::from_registry_key(&normalized)
                .or_else(|| Item::from_registry_key(stripped))
                .ok_or_else(|| {
                    ERROR_UNKNOWN_ITEM.create(reader, TextComponent::text(normalized))
                })?;

            ItemPredicate::Item(item).with_components(reader)
        }
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::ItemPredicate
    }

    fn examples(&self) -> Vec<String> {
        vec![
            "stick".to_string(),
            "minecraft:stick".to_string(),
            "#stick".to_string(),
            "*[damage=0]".to_string(),
        ]
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        builder.build()
    }
}

impl ItemPredicateArgumentType {
    pub fn get<S: crate::source::CommandSource>(
        context: &CommandContext<S>,
        name: &str,
    ) -> Result<ItemPredicate, CommandSyntaxError> {
        Ok(context.get_argument::<ItemPredicate>(name)?.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::DummySource;

    #[test]
    fn predicates_check_default_and_overridden_components() {
        let mut stack = ItemStack::new(1, &Item::DIAMOND_SWORD);
        let parse = |text: &str| {
            ArgumentType::<DummySource>::parse(
                &ItemPredicateArgumentType,
                &mut StringReader::new(text),
            )
            .unwrap()
        };
        let undamaged = parse("diamond_sword[damage=0]");
        assert!(undamaged.test(&stack));
        stack.set_damage(2);
        assert!(!undamaged.test(&stack));
        assert!(parse("*[!damage=0,count=1|count=2]").test(&stack));
        assert!(!parse("*[!damage]").test(&stack));
        let damaged = parse("*[damage~{damage:{min:2}},count~{max:1}]");
        assert!(damaged.test(&stack));
        assert!(!damaged.test(&ItemStack::new(1, &Item::STONE)));
    }
}
