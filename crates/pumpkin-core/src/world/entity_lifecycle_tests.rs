use std::error::Error;
use std::sync::Arc;

use pumpkin_data::{Block, dimension::Dimension, entity::EntityType, game_event::GameEvent};
use pumpkin_util::GameMode;
use pumpkin_util::math::{vector2::Vector2, vector3::Vector3};

use crate::block::entities::sculk_sensor::SculkSensorBlockEntity;
use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        Goal,
        look_at_entity::{LookAtEntityGoal, LookTargetSlot},
    },
    ai::test_support::{server, world as test_world},
    mob::Mob,
    passive::cow::CowEntity,
};
use crate::plugin::api::events::player::player_teleport::TeleportCause;
use crate::world::game_event::{GameEventContext, GameEventListener};
use crate::world::portal::{PortalDestination, TeleportTransition};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{chunk::ChunkData, world::BlockFlags};

type TestResult = Result<(), Box<dyn Error>>;

#[tokio::test]
async fn lifecycle_world_unload_releases_registered_entities_and_tracker() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = server(&folder).await?;
    for _ in 0..3 {
        let world = server.create_world("entity-lifecycle".to_owned(), Dimension::OVERWORLD);
        let cow = CowEntity::new(Entity::new(
            world.clone(),
            Vector3::new(0.5, 64.0, 0.5),
            &EntityType::COW,
        ));
        let id = cow.get_entity().entity_id;
        let weak_cow = Arc::downgrade(&cow);
        let weak_world = Arc::downgrade(&world);
        assert!(world.add_entity_silent(cow.clone()));
        assert!(world.get_entity_by_id(id).is_some());
        assert!(world.entity_tracker.has_entity_with_id(id));
        drop(cow);

        server.unload_world("entity-lifecycle").await?;
        assert!(world.entities.load().is_empty());
        assert!(!world.entity_tracker.has_entity_with_id(id));
        assert!(weak_cow.upgrade().is_none());
        drop(world);
        assert!(weak_world.upgrade().is_none());
    }
    server.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn lifecycle_world_reload_restores_saved_entity_once() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = server(&folder).await?;
    let world = server.create_world("saved-lifecycle".to_owned(), Dimension::OVERWORLD);
    let pos = Vector2::new(0, 0);
    let chunk = world.level.get_entity_chunk(pos).await;
    assert!(world.activate_entity_chunk(&chunk).is_some());
    let cow = CowEntity::new(Entity::new(
        world.clone(),
        Vector3::new(0.5, 64.0, 0.5),
        &EntityType::COW,
    ));
    let uuid = cow.get_entity().entity_uuid;
    let old = Arc::downgrade(&cow);
    assert!(world.add_entity_silent(cow.clone()));
    drop(cow);
    drop(chunk);
    server.unload_world("saved-lifecycle").await?;
    assert!(old.upgrade().is_none());
    drop(world);

    let reloaded = server.create_world("saved-lifecycle".to_owned(), Dimension::OVERWORLD);
    let chunk = reloaded.level.get_entity_chunk(pos).await;
    let restored = reloaded
        .activate_entity_chunk(&chunk)
        .ok_or("chunk already active")?;
    assert!(matches!(&restored[..], [entity] if entity.get_entity().entity_uuid == uuid));
    assert_eq!(reloaded.entities.load().len(), 1);
    assert!(reloaded.get_entity_by_uuid(uuid).is_some());
    drop(restored);
    drop(chunk);
    server.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn lifecycle_unload_releases_block_listener_sources() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = server(&folder).await?;
    let world = server.create_world("listener-lifecycle".to_owned(), Dimension::OVERWORLD);
    let chunk = Vector2::new(0, 0);
    world
        .level
        .loaded_chunks
        .insert(chunk, ChunkData::empty_sync(0, 0));
    let pos = BlockPos::new(4, 64, 4);
    world.set_block_state(
        &pos,
        Block::SCULK_SENSOR.default_state.id,
        BlockFlags::NOTIFY_ALL,
    );
    let sensor = Arc::new(SculkSensorBlockEntity::new(pos));
    world.add_block_entity(sensor.clone());
    let cow = CowEntity::new(Entity::new(
        world.clone(),
        Vector3::new(6.5, 64.5, 4.5),
        &EntityType::COW,
    ));
    let weak_cow = Arc::downgrade(&cow);
    let weak_world = Arc::downgrade(&world);
    assert!(world.add_entity_silent(cow.clone()));
    assert!(sensor.handle_game_event(
        &world,
        GameEvent::Step,
        &GameEventContext::new(Some(cow.as_ref()), None),
        cow.get_entity().pos.load(),
    ));
    drop(sensor);
    drop(cow);
    server.unload_world("listener-lifecycle").await?;
    assert!(world.block_entities.is_empty());
    assert!(weak_cow.upgrade().is_none());
    drop(world);
    assert!(weak_world.upgrade().is_none());
    server.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn lifecycle_shutdown_releases_world_portal_and_entities() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = server(&folder).await?;
    let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
    let cow = CowEntity::new(Entity::new(
        world.clone(),
        Vector3::new(0.5, 64.0, 0.5),
        &EntityType::COW,
    ));
    let id = cow.get_entity().entity_id;
    let weak_cow = Arc::downgrade(&cow);
    let weak_world = Arc::downgrade(&world);
    assert!(world.add_entity_silent(cow.clone()));
    drop(cow);

    server.shutdown().await;
    assert!(world.entities.load().is_empty());
    assert!(!world.entity_tracker.has_entity_with_id(id));
    assert!(weak_cow.upgrade().is_none());
    drop(world);
    drop(server);
    assert!(weak_world.upgrade().is_none());
    Ok(())
}

#[tokio::test]
async fn lifecycle_shutdown_discards_pending_portal_destinations() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = server(&folder).await?;
    let source = server.get_world_from_dimension(&Dimension::OVERWORLD);
    let destination = server.create_world("queued-destination".to_owned(), Dimension::OVERWORLD);
    let weak_source = Arc::downgrade(&source);
    let weak_destination = Arc::downgrade(&destination);
    source
        .queue_portal_teleport(
            123,
            0,
            TeleportCause::NetherPortal,
            PortalDestination::Ready(TeleportTransition::absolute(
                destination.clone(),
                Vector3::new(1.0, 64.0, 1.0),
                None,
                None,
            )),
        )
        .await;
    source
        .queue_portal_teleport(
            124,
            0,
            TeleportCause::NetherPortal,
            PortalDestination::Ready(TeleportTransition::absolute(
                source.clone(),
                Vector3::new(1.0, 64.0, 1.0),
                None,
                None,
            )),
        )
        .await;
    drop(destination);
    server.shutdown().await;
    assert!(source.pending_portal_teleports.is_empty());
    drop(source);
    drop(server);
    assert!(weak_source.upgrade().is_none());
    assert!(weak_destination.upgrade().is_none());
    Ok(())
}

#[tokio::test]
async fn lifecycle_shutdown_disconnects_remaining_simulated_players() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = server(&folder).await?;
    let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
    let simulated = server
        .spawn_simulated_player(
            &world,
            "Lifecycle",
            Vector3::new(0.5, 64.0, 0.5),
            GameMode::Survival,
        )
        .await?;
    let player = simulated.player();
    let id = player.entity_id();
    let weak_player = Arc::downgrade(player);
    let weak_world = Arc::downgrade(&world);
    assert!(world.entity_tracker.has_entity_with_id(id));
    server.shutdown().await;
    assert!(!simulated.is_connected());
    assert!(server.player_list().is_empty());
    assert!(!world.entity_tracker.has_entity_with_id(id));
    drop(simulated);
    assert!(weak_player.upgrade().is_none());
    drop(world);
    drop(server);
    assert!(weak_world.upgrade().is_none());
    Ok(())
}

#[tokio::test]
async fn lifecycle_shutdown_releases_closed_client_player_cycle() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = server(&folder).await?;
    let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
    let (player, _peer) =
        crate::entity::ai::test_support::java_sound_recipient(&server, &world, "ClosedLifecycle")?;
    let weak_player = Arc::downgrade(&player);
    let client = player.client.java().ok_or("missing Java client")?;
    client.close();
    client.await_tasks().await;
    assert!(server.player_list().is_empty());
    drop(player);
    server.shutdown().await;
    assert!(weak_player.upgrade().is_none());
    drop(world);
    drop(server);
    Ok(())
}

#[tokio::test]
async fn lifecycle_chunk_reload_releases_each_old_instance() -> TestResult {
    let folder = tempfile::tempdir()?;
    let world = test_world(&folder);
    let pos = Vector2::new(0, 0);
    let mut chunk = world.level.get_entity_chunk(pos).await;
    assert!(world.activate_entity_chunk(&chunk).is_some());
    let cow = CowEntity::new(Entity::new(
        world.clone(),
        Vector3::new(0.5, 64.0, 0.5),
        &EntityType::COW,
    ));
    let uuid = cow.get_entity().entity_uuid;
    assert!(world.add_entity_silent(cow.clone()));
    drop(cow);

    for _ in 0..3 {
        let entity = world.get_entity_by_uuid(uuid).ok_or("missing cow")?;
        let id = entity.get_entity().entity_id;
        let old = Arc::downgrade(&entity);
        drop(entity);
        world.remove_entities_in_chunks([pos]).await;
        assert!(world.get_entity_by_uuid(uuid).is_none());
        assert!(!world.entity_tracker.has_entity_with_id(id));
        assert!(old.upgrade().is_none());
        world.level.clean_entity_chunks([pos]);
        drop(chunk);
        chunk = world.level.get_entity_chunk(pos).await;
        let restored = world
            .activate_entity_chunk(&chunk)
            .ok_or("chunk already active")?;
        assert!(matches!(&restored[..], [entity] if entity.get_entity().entity_uuid == uuid));
        drop(restored);
        assert_eq!(world.entities.load().len(), 1);
    }
    world.shutdown().await.map_err(std::io::Error::other)?;
    Ok(())
}

#[tokio::test]
async fn lifecycle_death_and_transfer_release_old_registrations() -> TestResult {
    let folder = tempfile::tempdir()?;
    let server = server(&folder).await?;
    let source = server.get_world_from_dimension(&Dimension::OVERWORLD);
    let destination = server.create_world("transfer".to_owned(), Dimension::OVERWORLD);
    let cow = CowEntity::new(Entity::new(
        source.clone(),
        Vector3::new(0.5, 64.0, 0.5),
        &EntityType::COW,
    ));
    let uuid = cow.get_entity().entity_uuid;
    let source_id = cow.get_entity().entity_id;
    let old = Arc::downgrade(&cow);
    assert!(source.add_entity_silent(cow.clone()));
    assert!(
        cow.teleport_with_cause(
            Vector3::new(4.5, 64.0, 0.5),
            None,
            None,
            destination.clone(),
            TeleportCause::Unknown,
        )
        .is_some()
    );
    assert!(source.get_entity_by_uuid(uuid).is_none());
    assert!(!source.entity_tracker.has_entity_with_id(source_id));
    drop(cow);
    assert!(old.upgrade().is_none());

    let transferred = destination
        .get_entity_by_uuid(uuid)
        .ok_or("missing transfer")?;
    let dest_id = transferred.get_entity().entity_id;
    let weak = Arc::downgrade(&transferred);
    assert!(destination.entity_tracker.has_entity_with_id(dest_id));
    transferred.kill(transferred.as_ref());
    let living = transferred.get_living_entity().ok_or("not living")?;
    assert!(living.is_dead_or_dying());
    for _ in 0..21 {
        transferred.tick(transferred.as_ref(), &server);
    }
    assert!(destination.get_entity_by_uuid(uuid).is_none());
    assert!(!destination.entity_tracker.has_entity_with_id(dest_id));
    drop(transferred);
    assert!(weak.upgrade().is_none());
    server.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn lifecycle_removed_goal_releases_pending_and_selected_targets() -> TestResult {
    for select_target in [false, true] {
        let folder = tempfile::tempdir()?;
        let world = test_world(&folder);
        let cow = |x| {
            CowEntity::new(Entity::new(
                world.clone(),
                Vector3::new(x, 64.0, 0.5),
                &EntityType::COW,
            ))
        };
        let owner = cow(0.5);
        let target = cow(4.5);
        let weak_target = Arc::downgrade(&target);
        let mob: Arc<dyn Mob> = owner.clone();
        let slot = Arc::new(LookTargetSlot::default());
        let mut goal =
            LookAtEntityGoal::new(Arc::downgrade(&mob), &EntityType::PLAYER, 6.0, 1.0, false)
                .with_target_slot(slot.clone());
        slot.set_target(Some(target.clone()));
        if select_target {
            assert!(goal.can_start(owner.as_ref()));
        }
        owner
            .get_mob_entity()
            .goals_selector
            .add_goal(1, Box::new(goal));
        assert!(world.add_entity_silent(owner.clone()));
        drop(slot);
        drop(target);
        assert!(weak_target.upgrade().is_some());
        assert!(world.discard_entity(owner.as_ref()));
        assert!(weak_target.upgrade().is_none());
        world.shutdown().await.map_err(std::io::Error::other)?;
    }
    Ok(())
}
