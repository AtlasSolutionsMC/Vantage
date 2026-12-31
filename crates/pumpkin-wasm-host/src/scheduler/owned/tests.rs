use pumpkin_data::dimension::Dimension;
use pumpkin_util::world_seed::Seed;
use pumpkin_world::{chunk::ChunkData, level::Level, world_info::LevelData};

use super::*;

fn world(folder: &tempfile::TempDir) -> Arc<World> {
    Arc::new(World::load(
        Level::from_root_folder(
            &Default::default(),
            folder.path().to_path_buf(),
            0,
            Dimension::OVERWORLD.clone(),
        )
        .unwrap(),
        Arc::new(Arc::new(LevelData::default(Seed(0))).into()),
        Dimension::OVERWORLD.clone(),
        pumpkin_core::block::registry::default_registry(),
        Weak::new(),
    ))
}

fn chunk_entry(world: &Arc<World>, delay: u64) -> Entry {
    let pos = Vector2::new(0, 0);
    world
        .level
        .loaded_chunks
        .insert(pos, ChunkData::empty_sync(0, 0));
    let (arrival, ticket) = world.level.begin_chunk_fetch(pos, false).unwrap();
    Entry {
        due: delay,
        order: 1,
        loading: Some(arrival),
        running: false,
        task: Arc::new(Task {
            plugin: Weak::new(),
            target: Target::Chunk {
                world: Arc::downgrade(world),
                pos,
                _ticket: ticket,
            },
            request: OwnedTask {
                target: TaskTarget::Chunk((world.uuid.into(), 0, 0)),
                parallel_reads: false,
                handler_id: 1,
                retired_handler_id: 2,
                delay_ticks: delay,
                period_ticks: None,
            },
        }),
    }
}

#[tokio::test]
async fn initial_chunk_fetch_does_not_consume_the_delay() {
    let folder = tempfile::tempdir().unwrap();
    let world = world(&folder);
    let mut entry = chunk_entry(&world, 3);
    let pos = Vector2::new(0, 0);
    entry.loading = Some(world.level.chunk_listener.add_single_chunk_listener(pos));
    let worlds = std::slice::from_ref(&world);
    for tick in 1..=3 {
        assert!(entry.turn(1, tick, worlds).is_none());
    }
    let chunk = world.level.loaded_chunks.get(&pos).unwrap().clone();
    world.level.chunk_listener.process_new_chunk(pos, &chunk);
    assert!(entry.turn(1, 4, worlds).is_none());
    assert!(entry.turn(1, 5, worlds).is_none());
    assert!(!entry.turn(1, 6, worlds).unwrap().retire);
    drop(entry);
    world.level.shutdown().await;
}

#[tokio::test]
async fn removing_the_world_retires_tasks_before_their_deadline() {
    let folder = tempfile::tempdir().unwrap();
    let world = world(&folder);
    let mut entry = chunk_entry(&world, 1_000);
    assert!(entry.turn(1, 1, std::slice::from_ref(&world)).is_none());
    assert!(!world.regions().is_closed());
    assert!(entry.turn(1, 2, &[]).unwrap().retire);
    drop(entry);
    world.level.shutdown().await;
}
