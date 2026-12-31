use std::sync::{Arc, LazyLock, Mutex, Weak};

use rustc_hash::FxHashMap;
use uuid::Uuid;

use super::{EntityBase, RemovalReason, weak_slot::WeakSlot};

type Targets = FxHashMap<Uuid, Vec<Weak<WeakSlot<dyn EntityBase>>>>;
static TARGETS: LazyLock<Mutex<Targets>> = LazyLock::new(Mutex::default);

/// Follows a live instance across dimension transfers, never a newly spawned namesake.
pub struct EntityTaskTarget {
    uuid: Uuid,
    slot: Option<Arc<WeakSlot<dyn EntityBase>>>,
}

impl EntityTaskTarget {
    #[must_use]
    pub fn track(entity: &Arc<dyn EntityBase>) -> Self {
        let uuid = entity.get_entity().entity_uuid;
        let mut targets = TARGETS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entries = targets.entry(uuid).or_default();
        let slot = entries
            .iter()
            .filter_map(Weak::upgrade)
            .find(|slot| {
                slot.get()
                    .is_some_and(|current| Arc::ptr_eq(&current, entity))
            })
            .unwrap_or_else(|| {
                let slot = Arc::new(WeakSlot::new());
                slot.set(entity);
                entries.push(Arc::downgrade(&slot));
                slot
            });
        Self {
            uuid,
            slot: Some(slot),
        }
    }

    /// A dimension transfer temporarily removes the original from its world. Its slot
    /// is still live until transfer publishes the replacement or clears it on failure.
    #[must_use]
    pub fn current(&self) -> Option<Arc<dyn EntityBase>> {
        self.slot.as_ref()?.get().filter(|entity| {
            let base = entity.get_entity();
            entity
                .get_player()
                .is_none_or(|player| !player.client.closed())
                && (!base.is_removed()
                    || base.removal_reason.load() == Some(RemovalReason::ChangedDimension))
        })
    }
}

impl Drop for EntityTaskTarget {
    fn drop(&mut self) {
        let mut targets = TARGETS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Drop under the same lock as registration so concurrent last owners cannot leave a dead slot.
        drop(self.slot.take());
        if let Some(entries) = targets.get_mut(&self.uuid) {
            entries.retain(|slot| slot.strong_count() != 0);
            if entries.is_empty() {
                targets.remove(&self.uuid);
            }
        }
    }
}

pub(super) fn transfer(previous: &Arc<dyn EntityBase>, next: Option<&Arc<dyn EntityBase>>) {
    let Some(targets) = LazyLock::get(&TARGETS) else {
        return;
    };
    let targets = targets
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(entries) = targets.get(&previous.get_entity().entity_uuid) {
        for slot in entries.iter().filter_map(Weak::upgrade) {
            if slot
                .get()
                .is_some_and(|entity| Arc::ptr_eq(&entity, previous))
            {
                if let Some(next) = next {
                    slot.set(next);
                } else {
                    slot.clear();
                }
            }
        }
    }
}
