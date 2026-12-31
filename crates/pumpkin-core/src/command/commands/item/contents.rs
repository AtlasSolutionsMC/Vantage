use pumpkin_data::{
    data_component::DataComponent,
    data_component_impl::{BundleContentsImpl, ChargedProjectilesImpl, ContainerImpl},
    item_stack::ItemStack,
};

use super::Slot;

#[derive(Clone, Copy)]
pub(super) enum Component {
    Container,
    Bundle,
    Projectiles,
}

impl Component {
    pub(super) fn parse(name: &str) -> Option<Self> {
        match DataComponent::try_from_name(name)? {
            DataComponent::Container => Some(Self::Container),
            DataComponent::BundleContents => Some(Self::Bundle),
            DataComponent::ChargedProjectiles => Some(Self::Projectiles),
            _ => None,
        }
    }

    fn read(self, stack: &ItemStack) -> Contents {
        match self {
            Self::Container => Contents::Container(
                stack
                    .get_data_component::<ContainerImpl>()
                    .map(|data| {
                        data.slots()
                            .into_iter()
                            .map(|slot| slot.cloned().unwrap_or_else(|| ItemStack::EMPTY.clone()))
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            Self::Bundle => Contents::Bundle(
                stack
                    .get_data_component::<BundleContentsImpl>()
                    .cloned()
                    .unwrap_or(BundleContentsImpl::EMPTY),
            ),
            Self::Projectiles => Contents::Projectiles(
                stack
                    .get_data_component::<ChargedProjectilesImpl>()
                    .map(|data| {
                        data.projectiles
                            .iter()
                            .filter_map(ItemStack::read_item_stack)
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
        }
    }

    // A contents source edits a temporary copy and publishes the outer stack once.
    pub(super) fn visit(
        self,
        slot: Slot<'_>,
        grow: bool,
        mut visit: impl FnMut(Slot<'_>) -> bool,
    ) -> bool {
        let mut stack = slot.read();
        if stack.is_empty() {
            return false;
        }
        let mut contents = self.read(&stack);
        let mut changed = false;
        for index in 0..contents.items().len() {
            changed |= visit(Slot::Nested(&mut contents, index));
        }
        if grow {
            while contents.can_grow() {
                let index = contents.items().len();
                if !visit(Slot::Nested(&mut contents, index)) {
                    break;
                }
                changed = true;
            }
        }
        if !changed {
            return false;
        }
        contents.write(&mut stack);
        slot.write(stack)
    }
}

pub(super) enum Contents {
    Container(Vec<ItemStack>),
    Bundle(BundleContentsImpl),
    Projectiles(Vec<ItemStack>),
}

impl Contents {
    pub(super) fn items(&self) -> &[ItemStack] {
        match self {
            Self::Container(items) | Self::Projectiles(items) => items,
            Self::Bundle(bundle) => &bundle.items,
        }
    }

    const fn can_grow(&self) -> bool {
        const MAX_PROJECTILES: usize = 1024;
        match self {
            Self::Container(items) => items.len() < ContainerImpl::MAX_SIZE,
            Self::Projectiles(items) => items.len() < MAX_PROJECTILES,
            // The next stack must fit in its entirety; replace checks its weight.
            Self::Bundle(_) => true,
        }
    }

    pub(super) fn replace(&mut self, index: usize, stack: ItemStack) -> bool {
        let items = match self {
            Self::Container(items) | Self::Projectiles(items) => items,
            Self::Bundle(bundle) => {
                if index == bundle.items.len() && stack.is_empty() {
                    return false;
                }
                let old = (index < bundle.items.len()).then(|| bundle.items.remove(index));
                if !stack.is_empty() && bundle.max_amount_to_add(&stack) < stack.item_count {
                    if let Some(old) = old {
                        bundle.items.insert(index, old);
                    }
                    return false;
                }
                bundle.items.insert(index, stack);
                return true;
            }
        };
        if index == items.len() {
            items.push(stack);
        } else {
            items[index] = stack;
        }
        true
    }

    fn write(self, stack: &mut ItemStack) {
        match self {
            Self::Container(items) => stack.set_data_component(ContainerImpl {
                items: items
                    .into_iter()
                    .enumerate()
                    .filter(|(_, s)| !s.is_empty())
                    .map(|(index, item)| (index as u8, item))
                    .collect(),
            }),
            Self::Projectiles(items) => stack.set_data_component(ChargedProjectilesImpl {
                projectiles: items.iter().filter_map(ItemStack::to_nbt).collect(),
            }),
            Self::Bundle(mut bundle) => {
                // BundleContents.Mutable merges into the last matching stack in slot order.
                let mut merged: Vec<ItemStack> = Vec::new();
                for item in bundle.items.into_iter().rev().filter(|s| !s.is_empty()) {
                    if item.is_stackable()
                        && let Some(existing) = merged
                            .iter_mut()
                            .find(|s| s.are_items_and_components_equal(&item))
                    {
                        existing.item_count = existing.item_count.saturating_add(item.item_count);
                    } else {
                        merged.push(item);
                    }
                }
                merged.reverse();
                bundle.items = merged;
                stack.set_data_component(bundle);
            }
        }
    }
}
