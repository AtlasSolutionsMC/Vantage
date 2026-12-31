use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::identifier::Identifier;
use pumpkin_world::world_info::{
    WorldInfoError,
    data_files::{read_overworld_saved_data, write_saved_data},
};

use crate::command::CommandSender;
use crate::server::Server;

const SCHEDULED_EVENTS_FILE: &str = "scheduled_events.dat";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledFunctionEvent {
    pub id: String,
    pub trigger_tick: i64,
    pub function_name: String,
    pub is_tag: bool,
}

impl ScheduledFunctionEvent {
    fn from_nbt(tag: &NbtTag) -> Option<Self> {
        let event = tag.extract_compound()?;
        let callback = event.get_compound("callback")?;
        let is_tag = match callback.get_string("type")? {
            "minecraft:function" | "function" => false,
            "minecraft:function_tag" | "function_tag" => true,
            _ => return None,
        };
        let function_name = Identifier::parse(callback.get_string("id")?)
            .ok()?
            .to_string();
        Some(Self {
            id: event.get_string("id")?.to_owned(),
            trigger_tick: event.get_numeric_long("trigger_time")?,
            function_name,
            is_tag,
        })
    }

    fn to_nbt(&self) -> NbtTag {
        let mut callback = NbtCompound::new();
        let kind = if self.is_tag {
            "minecraft:function_tag"
        } else {
            "minecraft:function"
        };
        callback.put_string("type", kind.to_owned());
        callback.put_string("id", self.function_name.clone());
        let mut event = NbtCompound::new();
        event.put_string("id", self.id.clone());
        event.put_long("trigger_time", self.trigger_tick);
        event.put_compound("callback", callback);
        NbtTag::Compound(event)
    }
}

type Events = BTreeMap<i64, VecDeque<ScheduledFunctionEvent>>;

#[derive(Default)]
pub struct ScheduledFunctionQueue {
    queue: Mutex<Events>,
}

impl ScheduledFunctionQueue {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            queue: Mutex::new(BTreeMap::new()),
        }
    }

    pub(super) fn load(folder: &Path) -> Result<Self, WorldInfoError> {
        let queue = Self::new();
        if let Some(data) = read_overworld_saved_data(folder, SCHEDULED_EVENTS_FILE)? {
            let invalid =
                || WorldInfoError::DeserializationError("Invalid scheduled_events.dat".into());
            for tag in data.get_list("events").ok_or_else(invalid)? {
                let event = ScheduledFunctionEvent::from_nbt(tag).ok_or_else(invalid)?;
                queue.schedule(
                    event.id,
                    event.trigger_tick,
                    event.function_name,
                    event.is_tag,
                    false,
                );
            }
        }
        Ok(queue)
    }

    pub(super) fn save(&self, folder: &Path) -> Result<(), WorldInfoError> {
        let events = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .flatten()
            .map(ScheduledFunctionEvent::to_nbt)
            .collect();
        let mut data = NbtCompound::new();
        data.put_list("events", events);
        write_saved_data(folder, SCHEDULED_EVENTS_FILE, data)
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
        if !events.iter().any(|event| event.id == id) {
            events.push_back(ScheduledFunctionEvent {
                id,
                trigger_tick,
                function_name,
                is_tag,
            });
        }
    }

    fn remove_id(queue: &mut Events, id: &str) -> usize {
        let mut count = 0;
        queue.retain(|_, events| {
            let before = events.len();
            events.retain(|event| event.id != id);
            count += before - events.len();
            !events.is_empty()
        });
        count
    }

    pub fn remove(&self, id: &str) -> usize {
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Self::remove_id(&mut queue, id)
    }

    #[must_use]
    pub fn get_event_ids(&self) -> Vec<String> {
        let mut ids: Vec<_> = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .flatten()
            .map(|event| event.id.clone())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    fn pop_due(&self, current_tick: i64) -> Option<ScheduledFunctionEvent> {
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut first = queue.first_entry()?;
        if *first.key() > current_tick {
            return None;
        }
        let event = first.get_mut().pop_front();
        if first.get().is_empty() {
            first.remove();
        }
        event
    }

    pub fn tick(&self, server: &Arc<Server>, current_tick: i64) {
        // A callback can cancel another event due on the same tick.
        while let Some(event) = self.pop_due(current_tick) {
            let source = CommandSender::Console
                .into_source(server)
                .with_output(CommandSender::Dummy)
                .with_silent();
            let name = if event.is_tag {
                format!("#{}", event.function_name)
            } else {
                event.function_name
            };
            let _ = server
                .datapack_manager
                .execute_function(server, &source, &name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reloading_keeps_fifo_order_and_cancellation_between_callbacks()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let queue = ScheduledFunctionQueue::new();
        for id in ["#test:first", "test:second", "test:third", "#test:first"] {
            queue.schedule(
                id.into(),
                12,
                id.trim_start_matches('#').into(),
                id.starts_with('#'),
                false,
            );
        }
        queue.schedule("test:second".into(), 18, "test:second".into(), false, false);
        queue.save(dir.path())?;
        let loaded = ScheduledFunctionQueue::load(dir.path())?;
        assert!(loaded.pop_due(11).is_none());
        let first = loaded.pop_due(12).ok_or("no first event")?;
        assert!(first.is_tag);
        assert_eq!(first.function_name, "test:first");
        assert_eq!(loaded.remove("test:second"), 2);
        assert_eq!(loaded.pop_due(12).ok_or("no third event")?.id, "test:third");
        assert!(loaded.pop_due(18).is_none());
        Ok(())
    }
}
