use crate::{command::CommandSender, server::Server, world::World};
use pumpkin_nbt::{NbtCompound, tag::NbtTag};
use pumpkin_util::identifier::Identifier;
use pumpkin_world::world_info::{
    WorldInfoError,
    data_files::{read_overworld_saved_data, write_saved_data},
};
use std::path::Path;

const SCHEDULED_EVENTS_FILE: &str = "scheduled_events.dat";
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledFunctionEvent {
    pub id: String,
    pub trigger_tick: i64,
    pub function_name: String,
    pub is_tag: bool,
}

#[derive(Default)]
pub struct ScheduledFunctionQueue {
    // A tick preserves insertion order and contains at most one event per ID.
    queue: Mutex<BTreeMap<i64, VecDeque<ScheduledFunctionEvent>>>,
}

impl ScheduledFunctionQueue {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            queue: Mutex::new(BTreeMap::new()),
        }
    }

    pub(crate) fn from_events(events: &[NbtTag]) -> Option<Self> {
        let queue = Self::new();
        for tag in events {
            let entry = tag.extract_compound()?;
            let trigger_tick = entry.get_numeric_long("trigger_time")?;
            let id = entry.get_string("id")?.to_owned();
            let callback = entry.get_compound("callback")?;
            let name = Identifier::parse(callback.get_string("id")?).ok()?;
            let (function_name, is_tag) = match callback.get_string("type")? {
                "minecraft:function" | "function" => (name.to_string(), false),
                "minecraft:function_tag" | "function_tag" => (format!("#{name}"), true),
                _ => return None,
            };
            queue.schedule(id, trigger_tick, function_name, is_tag, false);
        }
        Some(queue)
    }

    pub(super) fn load(folder: &Path) -> Result<Self, WorldInfoError> {
        let Some(data) = read_overworld_saved_data(folder, SCHEDULED_EVENTS_FILE)? else {
            return Ok(Self::new());
        };
        data.get_list("events")
            .and_then(|events| Self::from_events(events))
            .ok_or_else(|| {
                WorldInfoError::DeserializationError("Invalid scheduled_events.dat".into())
            })
    }

    pub(super) fn save(&self, folder: &Path) -> Result<(), WorldInfoError> {
        let mut data = NbtCompound::new();
        data.put_list("events", self.pack());
        write_saved_data(folder, SCHEDULED_EVENTS_FILE, data)
    }

    pub(crate) fn pack(&self) -> Vec<NbtTag> {
        let queue = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        queue
            .values()
            .flatten()
            .map(|event| {
                let mut callback = NbtCompound::new();
                let kind = if event.is_tag {
                    "minecraft:function_tag"
                } else {
                    "minecraft:function"
                };
                callback.put_string("type", kind.to_owned());
                callback.put_string("id", event.function_name.trim_start_matches('#').to_owned());
                let mut entry = NbtCompound::new();
                entry.put_string("id", event.id.clone());
                entry.put_long("trigger_time", event.trigger_tick);
                entry.put_compound("callback", callback);
                NbtTag::Compound(entry)
            })
            .collect()
    }

    pub fn schedule(
        &self,
        id: String,
        trigger_tick: i64,
        function_name: String,
        is_tag: bool,
        replace: bool,
    ) {
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if replace {
            Self::remove_id(&mut queue, &id);
        }
        let events = queue.entry(trigger_tick).or_default();
        if events.iter().any(|event| event.id == id) {
            return;
        }
        events.push_back(ScheduledFunctionEvent {
            id,
            trigger_tick,
            function_name,
            is_tag,
        });
    }

    pub fn remove(&self, id: &str) -> usize {
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Self::remove_id(&mut queue, id)
    }

    fn remove_id(queue: &mut BTreeMap<i64, VecDeque<ScheduledFunctionEvent>>, id: &str) -> usize {
        let mut count = 0;
        queue.retain(|_, events| {
            let before = events.len();
            events.retain(|event| event.id != id);
            count += before - events.len();
            !events.is_empty()
        });
        count
    }

    #[must_use]
    pub fn get_event_ids(&self) -> Vec<String> {
        let queue = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut ids: Vec<String> = queue.values().flatten().map(|e| e.id.clone()).collect();
        drop(queue);
        ids.sort();
        ids.dedup();
        ids
    }

    fn pop_due(&self, current_tick: i64) -> Option<ScheduledFunctionEvent> {
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut entry = queue.first_entry()?;
        if *entry.key() > current_tick {
            return None;
        }
        let event = entry.get_mut().pop_front();
        if entry.get().is_empty() {
            entry.remove();
        }
        event
    }

    pub fn tick(&self, server: &Arc<Server>, world: &Arc<World>, current_tick: i64) {
        // A callback can cancel or replace the next event at this very tick.
        while let Some(event) = self.pop_due(current_tick) {
            let source = CommandSender::Console
                .into_source(server)
                .with_position(world.get_spawn_location().0.to_f64())
                .with_world(world.clone())
                .with_output(CommandSender::Dummy)
                .with_silent();
            let _ = server
                .datapack_manager
                .execute_function(server, &source, &event.function_name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reload_deduplicates_and_preserves_fifo_and_tag_ids() {
        let queue = ScheduledFunctionQueue::new();
        for id in ["#test:first", "test:second", "test:third"] {
            queue.schedule(id.into(), 12, id.into(), id.starts_with('#'), false);
        }
        let mut packed = queue.pack();
        packed.push(packed[0].clone());
        let loaded = ScheduledFunctionQueue::from_events(&packed).unwrap();
        assert!(loaded.pop_due(11).is_none());
        assert_eq!(loaded.pop_due(12).unwrap().function_name, "#test:first");
        assert_eq!(loaded.remove("test:second"), 1);
        assert_eq!(loaded.pop_due(12).unwrap().function_name, "test:third");
        assert!(loaded.pop_due(12).is_none());
    }

    #[test]
    fn append_deduplicates_only_identical_times_and_replace_preserves_other_ids() {
        let queue = ScheduledFunctionQueue::new();
        let add = |name: &str, time, replace| {
            queue.schedule(name.into(), time, name.into(), false, replace);
        };
        add("first", 2, false);
        add("second", 2, false);
        add("first", 2, false);
        add("first", 3, false);
        assert_eq!(queue.remove("first"), 2);
        add("first", 1, false);
        add("first", 2, true);
        assert!(queue.pop_due(1).is_none());
        assert_eq!(queue.pop_due(2).unwrap().id, "second");
        assert_eq!(queue.remove("first"), 1);
        assert!(queue.pop_due(2).is_none());
    }
}
