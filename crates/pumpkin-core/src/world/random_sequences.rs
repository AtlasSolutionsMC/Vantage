use std::collections::HashMap;
use std::path::Path;

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::identifier::Identifier;
use pumpkin_util::random::RandomImpl;
use pumpkin_util::random::xoroshiro128::Xoroshiro;
use pumpkin_world::world_info::{WorldInfoError, data_files::read_overworld_saved_data};

pub(crate) const RANDOM_SEQUENCES_FILE: &str = "random_sequences.dat";

/// A single random sequence wrapper.
pub struct RandomSequence {
    pub(super) rng: Xoroshiro,
}

impl RandomSequence {
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self {
            rng: Xoroshiro::from_seed(seed),
        }
    }

    pub fn random_between_inclusive(&mut self, min: i32, max: i32) -> i32 {
        if min >= max {
            return min;
        }
        self.rng.next_inbetween_i32(min, max)
    }
}

/// Persistent/runtime manager for server random sequences.
pub struct RandomSequences {
    salt: i32,
    include_world_seed: bool,
    include_sequence_id: bool,
    sequences: HashMap<String, RandomSequence>,
}

impl Default for RandomSequences {
    fn default() -> Self {
        Self::new()
    }
}

impl RandomSequences {
    #[must_use]
    pub fn new() -> Self {
        Self {
            salt: 0,
            include_world_seed: true,
            include_sequence_id: true,
            sequences: HashMap::new(),
        }
    }

    pub(crate) fn load(folder: &Path) -> Result<Self, WorldInfoError> {
        let Some(data) = read_overworld_saved_data(folder, RANDOM_SEQUENCES_FILE)? else {
            return Ok(Self::new());
        };
        let invalid =
            || WorldInfoError::DeserializationError("Invalid random_sequences.dat".into());
        let mut result = Self::new();
        result.set_seed_defaults(
            data.get_numeric_int("salt").ok_or_else(invalid)?,
            data.get_bool("include_world_seed").unwrap_or(true),
            data.get_bool("include_sequence_id").unwrap_or(true),
        );
        let sequences = data.get_compound("sequences").ok_or_else(invalid)?;
        for (name, tag) in &sequences.child_tags {
            let id = Identifier::parse(name).map_err(|_| invalid())?;
            let Some(&[lo, hi]) = tag
                .extract_compound()
                .and_then(|seq| seq.get_long_array("source"))
            else {
                return Err(invalid());
            };
            result.sequences.insert(
                id.to_string(),
                RandomSequence {
                    rng: Xoroshiro::new(lo as u64, hi as u64),
                },
            );
        }
        Ok(result)
    }

    pub(crate) fn to_nbt(&self) -> NbtCompound {
        let mut data = NbtCompound::new();
        data.put_int("salt", self.salt);
        if !self.include_world_seed {
            data.put_bool("include_world_seed", false);
        }
        if !self.include_sequence_id {
            data.put_bool("include_sequence_id", false);
        }
        let mut sequences = NbtCompound::new();
        for (key, sequence) in &self.sequences {
            let [lo, hi] = sequence.rng.state();
            let mut entry = NbtCompound::new();
            entry.put("source", NbtTag::LongArray(vec![lo as i64, hi as i64]));
            sequences.put_compound(key, entry);
        }
        data.put_compound("sequences", sequences);
        data
    }

    fn create_sequence(
        key: &str,
        world_seed: i64,
        salt: i32,
        include_world_seed: bool,
        include_sequence_id: bool,
    ) -> RandomSequence {
        let base_seed = if include_world_seed { world_seed } else { 0 };
        let seed = (base_seed ^ i64::from(salt)) as u64;
        if include_sequence_id {
            RandomSequence {
                rng: Xoroshiro::from_named_seed(seed, key),
            }
        } else {
            RandomSequence::new(seed)
        }
    }

    pub fn get_or_create(&mut self, sequence: &Identifier, world_seed: i64) -> &mut RandomSequence {
        let key = sequence.to_string();
        let salt = self.salt;
        let include_world_seed = self.include_world_seed;
        let include_sequence_id = self.include_sequence_id;
        self.sequences.entry(key).or_insert_with_key(|key| {
            Self::create_sequence(
                key,
                world_seed,
                salt,
                include_world_seed,
                include_sequence_id,
            )
        })
    }

    pub fn reset(&mut self, sequence: &Identifier, world_seed: i64) {
        self.reset_with_options(
            sequence,
            world_seed,
            self.salt,
            self.include_world_seed,
            self.include_sequence_id,
        );
    }

    pub fn reset_with_options(
        &mut self,
        sequence: &Identifier,
        world_seed: i64,
        salt: i32,
        include_world_seed: bool,
        include_sequence_id: bool,
    ) {
        let key = sequence.to_string();
        let value = Self::create_sequence(
            &key,
            world_seed,
            salt,
            include_world_seed,
            include_sequence_id,
        );
        self.sequences.insert(key, value);
    }

    pub fn clear(&mut self) -> usize {
        let count = self.sequences.len();
        self.sequences.clear();
        count
    }

    pub const fn set_seed_defaults(
        &mut self,
        salt: i32,
        include_world_seed: bool,
        include_sequence_id: bool,
    ) {
        self.salt = salt;
        self.include_world_seed = include_world_seed;
        self.include_sequence_id = include_sequence_id;
    }

    #[must_use]
    pub fn get_sequence_keys(&self) -> Vec<String> {
        self.sequences.keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_world::world_info::data_files::write_saved_data;

    #[test]
    fn saved_sequences_resume_the_vanilla_stream_and_keep_reset_defaults()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let id = Identifier::parse("minecraft:check").unwrap();
        let mut sequences = RandomSequences::new();
        sequences.set_seed_defaults(-7, true, true);
        let stream = sequences.get_or_create(&id, 4426);
        // 26.4.1 RandomSequences.CODEC after three nextInt(1_000_000) draws.
        for roll in [117_477, 528_501, 428_499] {
            assert_eq!(stream.random_between_inclusive(1, 1_000_000), roll);
        }
        sequences.set_seed_defaults(99, false, false);
        let data = sequences.to_nbt();
        let check = data
            .get_compound("sequences")
            .unwrap()
            .get_compound("minecraft:check")
            .unwrap();
        assert_eq!(
            check.get_long_array("source").unwrap(),
            &[-4_927_312_247_205_040_355, -7_706_237_912_306_655_143]
        );
        write_saved_data(dir.path(), RANDOM_SEQUENCES_FILE, data)?;
        let mut loaded = RandomSequences::load(dir.path())?;
        let resumed = loaded.get_or_create(&id, 4426);
        for roll in [620_454, 275_577] {
            assert_eq!(resumed.random_between_inclusive(1, 1_000_000), roll);
        }
        loaded.reset(&id, 4426);
        assert_eq!(
            loaded.get_or_create(&id, 4426).rng.state(),
            Xoroshiro::from_seed(99).state()
        );
        Ok(())
    }
}
