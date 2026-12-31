use std::{
    any::Any,
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use pumpkin_data::{
    damage::DamageType, dimension::Dimension, enchantment::Enchantment, item::Item,
    item_stack::ItemStack, screen::WindowType,
};
use pumpkin_inventory::{
    Inventory,
    crafting::crafting_screen_handler::CraftingTableScreenHandler,
    double::DoubleInventory,
    generic_container_screen_handler::create_generic_9x6,
    inventory::{Clearable, SimpleInventory},
    player::player_inventory::PlayerInventory,
    screen_handler::{InventoryPlayer, ScreenHandler, ScreenHandlerFactory, SharedScreenHandler},
};
use pumpkin_util::{GameMode, math::vector3::Vector3, text::TextComponent};

use crate::{
    entity::ai::test_support,
    plugin::{
        BoxFuture, EventPriority, EventRwHandler,
        api::events::{
            entity::entity_death::PlayerDeathEvent, player::inventory_close::InventoryCloseEvent,
        },
    },
    server::Server,
};

struct CountedInventory {
    inventory: SimpleInventory,
    closes: AtomicUsize,
}

impl CountedInventory {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            inventory: SimpleInventory::new(27),
            closes: AtomicUsize::new(0),
        })
    }
}

impl Clearable for CountedInventory {
    fn clear(&self) {
        self.inventory.clear();
    }
}

impl Inventory for CountedInventory {
    fn size(&self) -> usize {
        self.inventory.size()
    }
    fn is_empty(&self) -> bool {
        self.inventory.is_empty()
    }
    fn get_stack(&self, slot: usize) -> ItemStack {
        self.inventory.get_stack(slot)
    }
    fn remove_stack(&self, slot: usize) -> ItemStack {
        self.inventory.remove_stack(slot)
    }
    fn remove_stack_specific(&self, slot: usize, amount: u8) -> ItemStack {
        self.inventory.remove_stack_specific(slot, amount)
    }
    fn set_stack(&self, slot: usize, stack: ItemStack) {
        self.inventory.set_stack(slot, stack);
    }
    fn change_viewers(
        &self,
        opening: bool,
        _notify: &mut dyn FnMut(&pumpkin_inventory::ViewerCountTracker),
    ) {
        if !opening {
            self.closes.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct MenuFactory(Option<Arc<dyn Inventory>>);

impl ScreenHandlerFactory for MenuFactory {
    fn create_screen_handler(
        &self,
        sync_id: u8,
        inventory: &Arc<PlayerInventory>,
        player: &dyn InventoryPlayer,
    ) -> Option<SharedScreenHandler> {
        Some(self.0.as_ref().map_or_else(
            || {
                Arc::new(Mutex::new(CraftingTableScreenHandler::new(
                    sync_id, inventory, None,
                ))) as SharedScreenHandler
            },
            |chest| {
                Arc::new(Mutex::new(create_generic_9x6(
                    sync_id,
                    inventory,
                    chest.clone(),
                    player,
                ))) as SharedScreenHandler
            },
        ))
    }
    fn get_display_name(&self) -> TextComponent {
        TextComponent::text("Test menu")
    }
}

struct DeathPolicy(AtomicUsize);
impl EventRwHandler<PlayerDeathEvent> for DeathPolicy {
    fn handle<'a>(
        &'a self,
        _: &'a Arc<Server>,
        event: &'a mut PlayerDeathEvent,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            match self.0.load(Ordering::Relaxed) {
                1 => event.keep_inventory = true,
                2 => event.cancelled = true,
                _ => {}
            }
        })
    }
}

struct CloseObserver(Mutex<Vec<Option<WindowType>>>);
impl EventRwHandler<InventoryCloseEvent> for CloseObserver {
    fn handle<'a>(
        &'a self,
        _: &'a Arc<Server>,
        event: &'a mut InventoryCloseEvent,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.0.lock().unwrap().push(event.window_type);
            // A plugin may close the inventory while handling the close event.
            event.player.close_handled_screen();
        })
    }
}

fn add_stack(totals: &mut BTreeMap<u16, u32>, stack: &ItemStack) {
    if !stack.is_empty() {
        *totals.entry(stack.item.id).or_default() += u32::from(stack.item_count);
    }
}

fn inventory_totals(player: &crate::entity::player::Player) -> BTreeMap<u16, u32> {
    let inventory = player.inventory();
    let mut totals = BTreeMap::new();
    for i in 0..inventory.size() {
        add_stack(&mut totals, &inventory.get_stack(i));
    }
    totals
}

async fn spawn_test_player(
    server: &Arc<Server>,
    world: &Arc<crate::world::World>,
    name: &str,
) -> Result<Arc<crate::entity::player::simulated_player::SimulatedPlayer>, String> {
    server
        .spawn_simulated_player(
            world,
            name,
            Vector3::new(0.5, 64.0, 0.5),
            GameMode::Survival,
        )
        .await
}

fn drop_totals(world: &crate::world::World) -> BTreeMap<u16, u32> {
    let mut totals = BTreeMap::new();
    for entity in world.entities.load().iter() {
        if let Some(item) = entity.get_item_entity() {
            add_stack(&mut totals, &item.get_item_stack().lock().unwrap());
        }
    }
    totals
}

async fn check_chest_death(
    server: &Arc<Server>,
    world: &Arc<crate::world::World>,
    closes: &Arc<CloseObserver>,
) -> Result<(MenuFactory, ItemStack, BTreeMap<u16, u32>), Box<dyn std::error::Error>> {
    let first = CountedInventory::new();
    let second = CountedInventory::new();
    first.set_stack(0, ItemStack::new(7, &Item::OAK_LOG));
    second.set_stack(26, ItemStack::new(9, &Item::DIRT));
    let double = DoubleInventory::new(first.clone(), second.clone());
    let chest = MenuFactory(Some(double));
    let player_handle = spawn_test_player(server, world, "ChestDeath").await?;
    let player = player_handle.player();
    let mut cursed = ItemStack::new(1, &Item::DIAMOND_SWORD);
    cursed.enchant(&Enchantment::VANISHING_CURSE, 1);
    player
        .inventory()
        .set_stack(0, ItemStack::new(12, &Item::STONE));
    player.inventory().set_stack(1, cursed.clone());
    player
        .inventory()
        .set_stack(39, ItemStack::new(1, &Item::IRON_HELMET));
    player
        .inventory()
        .set_stack(40, ItemStack::new(2, &Item::COAL));
    let chest_id = player.open_handled_screen(&chest, None).unwrap();
    let chest_screen = player.current_screen_handler.lock().unwrap().clone();
    *chest_screen
        .lock()
        .unwrap()
        .get_behaviour()
        .cursor_stack
        .lock()
        .unwrap() = ItemStack::new(5, &Item::ARROW);
    player.living_entity.set_health(0.0);
    player
        .living_entity
        .on_death(DamageType::GENERIC, None, None);
    let expected = BTreeMap::from([
        (Item::STONE.id, 12),
        (Item::IRON_HELMET.id, 1),
        (Item::COAL.id, 2),
        (Item::ARROW.id, 5),
    ]);
    assert_eq!(drop_totals(world), expected);
    assert!(inventory_totals(player).is_empty());
    assert!(
        chest_screen
            .lock()
            .unwrap()
            .get_behaviour()
            .cursor_stack
            .lock()
            .unwrap()
            .is_empty()
    );
    assert_eq!(first.get_stack(0).item_count, 7);
    assert_eq!(second.get_stack(26).item_count, 9);
    assert_eq!(first.closes.load(Ordering::Relaxed), 1);
    assert_eq!(second.closes.load(Ordering::Relaxed), 1);
    assert_eq!(
        *closes.0.lock().unwrap(),
        vec![Some(WindowType::Generic9x6)]
    );
    player.close_screen_with_sync_id(Some(i32::from(chest_id)));
    player.close_handled_screen();
    player.on_handled_screen_closed();
    world.respawn_player(player, false).await;
    player.close_screen_with_sync_id(Some(i32::from(chest_id)));
    assert_eq!(drop_totals(world), expected);
    assert_eq!(closes.0.lock().unwrap().len(), 1);
    assert_eq!(first.closes.load(Ordering::Relaxed), 1);
    assert_eq!(second.closes.load(Ordering::Relaxed), 1);

    Ok((chest, cursed, expected))
}

async fn check_kept_crafting_death(
    server: &Arc<Server>,
    world: &Arc<crate::world::World>,
    policy: &Arc<DeathPolicy>,
    chest: &MenuFactory,
    cursed: &ItemStack,
    expected: &BTreeMap<u16, u32>,
) -> Result<(), Box<dyn std::error::Error>> {
    // The plugin keeps inventory even though the gamerule is false. Closing a
    // crafting table returns its inputs and cursor before that rule is applied.
    policy.0.store(1, Ordering::Relaxed);
    let handle = spawn_test_player(server, world, "CraftDeath").await?;
    let player = handle.player();
    player.inventory().set_stack(0, (*cursed).clone());
    player
        .inventory()
        .set_stack(1, ItemStack::new(4, &Item::STONE));
    let craft_id = player
        .open_handled_screen(&MenuFactory(None), None)
        .unwrap();
    let craft = player.current_screen_handler.lock().unwrap().clone();
    {
        let screen = craft.lock().unwrap();
        let behaviour = screen.get_behaviour();
        behaviour.slots[1].set_stack(ItemStack::new(2, &Item::OAK_LOG));
        behaviour.slots[9].set_stack(ItemStack::new(3, &Item::DIRT));
        *behaviour.cursor_stack.lock().unwrap() = ItemStack::new(6, &Item::ARROW);
    };
    player.living_entity.set_health(0.0);
    player
        .living_entity
        .on_death(DamageType::GENERIC, None, None);
    let kept = BTreeMap::from([
        (Item::DIAMOND_SWORD.id, 1),
        (Item::STONE.id, 4),
        (Item::OAK_LOG.id, 2),
        (Item::DIRT.id, 3),
        (Item::ARROW.id, 6),
    ]);
    assert_eq!(inventory_totals(player), kept);
    assert_eq!(drop_totals(world), *expected);
    {
        let screen = craft.lock().unwrap();
        let behaviour = screen.get_behaviour();
        assert!(behaviour.slots[1].get_stack().is_empty());
        assert!(behaviour.slots[9].get_stack().is_empty());
        assert!(behaviour.cursor_stack.lock().unwrap().is_empty());
    };
    // A late close for the old menu must not close a newly opened one.
    let new_id = player.open_handled_screen(chest, None).unwrap();
    player.close_screen_with_sync_id(Some(i32::from(craft_id)));
    assert_eq!(
        player
            .current_screen_handler
            .lock()
            .unwrap()
            .lock()
            .unwrap()
            .sync_id(),
        new_id
    );
    player.close_handled_screen();
    world.respawn_player(player, false).await;
    assert_eq!(inventory_totals(player), kept);
    assert!(player.inventory().get_stack(0).are_equal(cursed));
    assert_eq!(drop_totals(world), *expected);

    Ok(())
}

async fn check_grid_and_cancelled_death(
    server: &Arc<Server>,
    world: &Arc<crate::world::World>,
    policy: &Arc<DeathPolicy>,
    chest: &MenuFactory,
    closes: &Arc<CloseObserver>,
    expected: &mut BTreeMap<u16, u32>,
) -> Result<(), Box<dyn std::error::Error>> {
    // The personal crafting grid is also transient when no other menu is open.
    policy.0.store(0, Ordering::Relaxed);
    let handle = spawn_test_player(server, world, "GridDeath").await?;
    let player = handle.player();
    player
        .inventory()
        .set_stack(0, ItemStack::new(1, &Item::STONE));
    {
        let screen = player.player_screen_handler.lock().unwrap();
        let behaviour = screen.get_behaviour();
        behaviour.slots[2].set_stack(ItemStack::new(3, &Item::APPLE));
        *behaviour.cursor_stack.lock().unwrap() = ItemStack::new(2, &Item::BREAD);
    };
    player.living_entity.set_health(0.0);
    player
        .living_entity
        .on_death(DamageType::GENERIC, None, None);
    *expected.entry(Item::STONE.id).or_default() += 1;
    expected.insert(Item::APPLE.id, 3);
    expected.insert(Item::BREAD.id, 2);
    assert_eq!(drop_totals(world), *expected);
    assert!(inventory_totals(player).is_empty());
    world.respawn_player(player, false).await;
    assert_eq!(drop_totals(world), *expected);

    // Cancelling death leaves the active menu and its contents untouched.
    policy.0.store(2, Ordering::Relaxed);
    let handle = spawn_test_player(server, world, "CancelDeath").await?;
    let player = handle.player();
    let id = player.open_handled_screen(chest, None).unwrap();
    let screen = player.current_screen_handler.lock().unwrap().clone();
    *screen
        .lock()
        .unwrap()
        .get_behaviour()
        .cursor_stack
        .lock()
        .unwrap() = ItemStack::new(4, &Item::APPLE);
    let close_count = closes.0.lock().unwrap().len();
    player.living_entity.set_health(0.0);
    player
        .living_entity
        .on_death(DamageType::GENERIC, None, None);
    assert_eq!(
        player
            .current_screen_handler
            .lock()
            .unwrap()
            .lock()
            .unwrap()
            .sync_id(),
        id
    );
    assert_eq!(
        screen
            .lock()
            .unwrap()
            .get_behaviour()
            .cursor_stack
            .lock()
            .unwrap()
            .item_count,
        4
    );
    assert_eq!(closes.0.lock().unwrap().len(), close_count);
    assert_eq!(drop_totals(world), *expected);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_container_death_preserves_items_and_closes_once()
-> Result<(), Box<dyn std::error::Error>> {
    let folder = tempfile::tempdir()?;
    let server = test_support::server(&folder).await?;
    let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
    world.level_info.rcu(|info| {
        let mut next = (**info).clone();
        next.game_rules.keep_inventory = false;
        next
    });
    let policy = Arc::new(DeathPolicy(AtomicUsize::new(0)));
    let closes = Arc::new(CloseObserver(Mutex::new(Vec::new())));
    server
        .plugin_manager
        .register_blocking(policy.clone(), EventPriority::Normal, None);
    server
        .plugin_manager
        .register_blocking(closes.clone(), EventPriority::Normal, None);
    let (chest, cursed, mut expected) = check_chest_death(&server, &world, &closes).await?;
    check_kept_crafting_death(&server, &world, &policy, &chest, &cursed, &expected).await?;
    check_grid_and_cancelled_death(&server, &world, &policy, &chest, &closes, &mut expected)
        .await?;
    server.shutdown().await;
    Ok(())
}

// Force both old read/modify/write paths to reach their write before either
// commits. Atomic inventory updates bypass this deliberately blocked setter.
struct InterleavedInventory {
    inventory: SimpleInventory,
    writes: AtomicUsize,
    armed: std::sync::atomic::AtomicBool,
    barrier: std::sync::Barrier,
    replace_after_read: Mutex<Option<ItemStack>>,
}

impl InterleavedInventory {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            inventory: SimpleInventory::new(27),
            writes: AtomicUsize::new(0),
            armed: std::sync::atomic::AtomicBool::new(true),
            barrier: std::sync::Barrier::new(2),
            replace_after_read: Mutex::new(None),
        })
    }
}

impl Clearable for InterleavedInventory {
    fn clear(&self) {
        self.inventory.clear();
    }
}

impl Inventory for InterleavedInventory {
    fn size(&self) -> usize {
        self.inventory.size()
    }
    fn is_empty(&self) -> bool {
        self.inventory.is_empty()
    }
    fn get_stack(&self, slot: usize) -> ItemStack {
        let observed = self.inventory.get_stack(slot);
        if slot == 0
            && let Some(replacement) = self.replace_after_read.lock().unwrap().take()
        {
            self.inventory.set_stack(slot, replacement);
        }
        observed
    }
    fn remove_stack(&self, slot: usize) -> ItemStack {
        self.inventory.remove_stack(slot)
    }
    fn remove_stack_specific(&self, slot: usize, amount: u8) -> ItemStack {
        self.inventory.remove_stack_specific(slot, amount)
    }
    fn set_stack(&self, slot: usize, stack: ItemStack) {
        if slot == 0
            && self.armed.load(Ordering::Relaxed)
            && self.writes.fetch_add(1, Ordering::Relaxed) < 2
        {
            self.barrier.wait();
        }
        self.inventory.set_stack(slot, stack);
    }
    fn update_stack(&self, slot: usize, update: &mut dyn FnMut(&mut ItemStack) -> bool) -> bool {
        self.inventory.update_stack(slot, update)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn read_cursor(menu: &impl ScreenHandler) -> ItemStack {
    menu.get_behaviour().cursor_stack.lock().unwrap().clone()
}

fn check_quick_moves(
    first: &Arc<crate::entity::player::Player>,
    second: &Arc<crate::entity::player::Player>,
) {
    use pumpkin_inventory::generic_container_screen_handler::create_generic_9x3;
    use pumpkin_protocol::java::server::play::SlotActionType;
    let chest = InterleavedInventory::new();
    chest
        .inventory
        .set_stack(0, ItemStack::new(64, &Item::STONE));
    let run_clicks = |chest: &Arc<InterleavedInventory>, slot: i32| {
        let start = std::sync::Barrier::new(3);
        std::thread::scope(|scope| {
            for player in [first, second] {
                let chest: Arc<dyn Inventory> = chest.clone();
                let start = &start;
                scope.spawn(move || {
                    let mut menu =
                        create_generic_9x3(1, player.inventory(), chest, player.as_ref());
                    start.wait();
                    menu.on_slot_click(slot, 0, SlotActionType::QuickMove, player.as_ref());
                });
            }
            start.wait();
        });
        chest.armed.store(false, Ordering::Relaxed);
    };
    run_clicks(&chest, 0);
    let mut total = inventory_totals(first);
    for (id, count) in inventory_totals(second) {
        *total.entry(id).or_default() += count;
    }
    add_stack(&mut total, &chest.get_stack(0));
    assert_eq!(total, BTreeMap::from([(Item::STONE.id, 64)]));
    assert!(chest.is_empty());

    for player in [first, second] {
        for slot in 0..36 {
            player.inventory().set_stack(slot, ItemStack::EMPTY.clone());
        }
        player
            .inventory()
            .set_stack(0, ItemStack::new(23, &Item::DIRT));
    }
    let chest = InterleavedInventory::new();
    run_clicks(&chest, 54);
    let mut total = inventory_totals(first);
    for (id, count) in inventory_totals(second) {
        *total.entry(id).or_default() += count;
    }
    for slot in 0..chest.size() {
        add_stack(&mut total, &chest.get_stack(slot));
    }
    assert_eq!(total, BTreeMap::from([(Item::DIRT.id, 46)]));
    assert!(inventory_totals(first).is_empty());
    assert!(inventory_totals(second).is_empty());
    assert_eq!(chest.get_stack(0).item_count, 46);
}

fn check_cursor_transfers(
    first: &Arc<crate::entity::player::Player>,
    second: &Arc<crate::entity::player::Player>,
) {
    use pumpkin_inventory::generic_container_screen_handler::create_generic_9x3;
    use pumpkin_protocol::java::server::play::SlotActionType;
    // Two cursors compete for the last four spaces in a shared stack.
    let chest = InterleavedInventory::new();
    chest
        .inventory
        .set_stack(0, ItemStack::new(60, &Item::STONE));
    let start = std::sync::Barrier::new(3);
    let cursors = std::thread::scope(|scope| {
        let mut threads = Vec::new();
        for player in [first, second] {
            let chest: Arc<dyn Inventory> = chest.clone();
            let start = &start;
            threads.push(scope.spawn(move || {
                let mut menu = create_generic_9x3(1, player.inventory(), chest, player.as_ref());
                *menu.get_behaviour().cursor_stack.lock().unwrap() =
                    ItemStack::new(10, &Item::STONE);
                start.wait();
                menu.on_slot_click(0, 0, SlotActionType::Pickup, player.as_ref());
                read_cursor(&menu)
            }));
        }
        start.wait();
        threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect::<Vec<_>>()
    });
    chest.armed.store(false, Ordering::Relaxed);
    let mut total = BTreeMap::new();
    for cursor in cursors {
        add_stack(&mut total, &cursor);
    }
    add_stack(&mut total, &chest.get_stack(0));
    assert_eq!(total, BTreeMap::from([(Item::STONE.id, 80)]));
    assert_eq!(chest.get_stack(0).item_count, 64);

    // A stale swap must leave its cursor untouched if another viewer won.
    let chest = InterleavedInventory::new();
    chest
        .inventory
        .set_stack(0, ItemStack::new(5, &Item::STONE));
    let start = std::sync::Barrier::new(3);
    let cursors = std::thread::scope(|scope| {
        let mut threads = Vec::new();
        for (player, stack) in [
            (first, ItemStack::new(10, &Item::DIRT)),
            (second, ItemStack::new(7, &Item::APPLE)),
        ] {
            let chest: Arc<dyn Inventory> = chest.clone();
            let start = &start;
            threads.push(scope.spawn(move || {
                let mut menu = create_generic_9x3(1, player.inventory(), chest, player.as_ref());
                *menu.get_behaviour().cursor_stack.lock().unwrap() = stack;
                start.wait();
                menu.on_slot_click(0, 0, SlotActionType::Pickup, player.as_ref());
                read_cursor(&menu)
            }));
        }
        start.wait();
        threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect::<Vec<_>>()
    });
    chest.armed.store(false, Ordering::Relaxed);
    let mut total = BTreeMap::new();
    for cursor in cursors {
        add_stack(&mut total, &cursor);
    }
    add_stack(&mut total, &chest.get_stack(0));
    assert_eq!(
        total,
        BTreeMap::from([
            (Item::STONE.id, 5),
            (Item::DIRT.id, 10),
            (Item::APPLE.id, 7)
        ])
    );
}

fn check_swap_and_collect(
    first: &Arc<crate::entity::player::Player>,
    second: &Arc<crate::entity::player::Player>,
) {
    use pumpkin_inventory::generic_container_screen_handler::create_generic_9x3;
    use pumpkin_protocol::java::server::play::SlotActionType;
    let chest = InterleavedInventory::new();
    chest
        .inventory
        .set_stack(0, ItemStack::new(5, &Item::STONE));
    first
        .inventory()
        .set_stack(0, ItemStack::new(10, &Item::DIRT));
    second
        .inventory()
        .set_stack(0, ItemStack::new(7, &Item::APPLE));
    let start = std::sync::Barrier::new(3);
    std::thread::scope(|scope| {
        for player in [first, second] {
            let chest: Arc<dyn Inventory> = chest.clone();
            let start = &start;
            scope.spawn(move || {
                let mut menu = create_generic_9x3(1, player.inventory(), chest, player.as_ref());
                start.wait();
                menu.on_slot_click(0, 0, SlotActionType::Swap, player.as_ref());
            });
        }
        start.wait();
    });
    chest.armed.store(false, Ordering::Relaxed);
    let mut total = inventory_totals(first);
    for (id, count) in inventory_totals(second) {
        *total.entry(id).or_default() += count;
    }
    add_stack(&mut total, &chest.get_stack(0));
    assert_eq!(
        total,
        BTreeMap::from([
            (Item::STONE.id, 5),
            (Item::DIRT.id, 10),
            (Item::APPLE.id, 7)
        ])
    );
    // Collect-all also scans the hotbar. Isolate it from the preceding swap winner.
    for player in [first, second] {
        player.inventory().set_stack(0, ItemStack::EMPTY.clone());
    }
    // Another viewer replaces the stack after the collect-all scan reads it.
    let chest = InterleavedInventory::new();
    chest.armed.store(false, Ordering::Relaxed);
    chest
        .inventory
        .set_stack(0, ItemStack::new(5, &Item::STONE));
    *chest.replace_after_read.lock().unwrap() = Some(ItemStack::new(7, &Item::DIRT));
    let inventory: Arc<dyn Inventory> = chest.clone();
    let mut menu = create_generic_9x3(1, first.inventory(), inventory, first.as_ref());
    *menu.get_behaviour().cursor_stack.lock().unwrap() = ItemStack::new(1, &Item::STONE);
    menu.on_slot_click(1, 0, SlotActionType::PickupAll, first.as_ref());
    let mut total = BTreeMap::new();
    add_stack(
        &mut total,
        &menu.get_behaviour().cursor_stack.lock().unwrap(),
    );
    add_stack(&mut total, &chest.get_stack(0));
    assert_eq!(
        total,
        BTreeMap::from([(Item::STONE.id, 1), (Item::DIRT.id, 7)])
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_container_transfers_preserve_exact_totals() -> Result<(), Box<dyn std::error::Error>>
{
    let folder = tempfile::tempdir()?;
    let server = test_support::server(&folder).await?;
    let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
    let first_handle = server
        .spawn_simulated_player(
            &world,
            "ViewerOne",
            Vector3::new(0.5, 64.0, 0.5),
            GameMode::Survival,
        )
        .await?;
    let second_handle = server
        .spawn_simulated_player(
            &world,
            "ViewerTwo",
            Vector3::new(0.5, 64.0, 0.5),
            GameMode::Survival,
        )
        .await?;
    let first = first_handle.player();
    let second = second_handle.player();
    check_quick_moves(first, second);
    check_cursor_transfers(first, second);
    check_swap_and_collect(first, second);
    server.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn partial_transfers_and_disconnect_preserve_exact_totals()
-> Result<(), Box<dyn std::error::Error>> {
    use pumpkin_protocol::java::server::play::SlotActionType;

    let folder = tempfile::tempdir()?;
    let server = test_support::server(&folder).await?;
    let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
    let handle = server
        .spawn_simulated_player(
            &world,
            "Transfer",
            Vector3::new(0.5, 64.0, 0.5),
            GameMode::Survival,
        )
        .await?;
    let player = handle.player();
    let first = CountedInventory::new();
    let second = CountedInventory::new();
    let chest = DoubleInventory::new(first.clone(), second.clone());
    let factory = MenuFactory(Some(chest.clone()));
    // Only four items fit in the player inventory.
    for slot in 0..36 {
        player
            .inventory()
            .set_stack(slot, ItemStack::new(64, &Item::DIRT));
    }
    player
        .inventory()
        .set_stack(35, ItemStack::new(60, &Item::STONE));
    let mut mismatched = ItemStack::new(7, &Item::APPLE);
    assert!(!player.inventory().insert_stack(0, &mut mismatched));
    assert_eq!(mismatched.item_count, 7);
    assert_eq!(player.inventory().get_stack(0).item_count, 64);
    first.set_stack(0, ItemStack::new(20, &Item::STONE));
    let id = player.open_handled_screen(&factory, None).unwrap();
    let screen = player.current_screen_handler.lock().unwrap().clone();
    screen
        .lock()
        .unwrap()
        .on_slot_click(0, 0, SlotActionType::QuickMove, player.as_ref());
    assert_eq!(first.get_stack(0).item_count, 16);
    assert_eq!(player.inventory().get_stack(35).item_count, 64);
    // No room remains. A second shift-click must leave both sides unchanged.
    screen
        .lock()
        .unwrap()
        .on_slot_click(0, 0, SlotActionType::QuickMove, player.as_ref());
    assert_eq!(first.get_stack(0).item_count, 16);
    // Leave with a cursor stack and a personal crafting input. Both must be
    // returned or dropped before the save, while both chest halves stay intact.
    second.set_stack(26, ItemStack::new(8, &Item::OAK_LOG));
    *screen
        .lock()
        .unwrap()
        .get_behaviour()
        .cursor_stack
        .lock()
        .unwrap() = ItemStack::new(3, &Item::APPLE);
    {
        let personal = player.player_screen_handler.lock().unwrap();
        personal.get_behaviour().slots[1].set_stack(ItemStack::new(2, &Item::BREAD));
    };
    server.player_data_storage.handle_player_leave(player)?;
    player.on_handled_screen_closed();
    player.close_screen_with_sync_id(Some(i32::from(id)));
    assert_eq!(first.closes.load(Ordering::Relaxed), 1);
    assert_eq!(second.closes.load(Ordering::Relaxed), 1);
    assert_eq!(first.get_stack(0).item_count, 16);
    assert_eq!(second.get_stack(26).item_count, 8);
    assert!(
        screen
            .lock()
            .unwrap()
            .get_behaviour()
            .cursor_stack
            .lock()
            .unwrap()
            .is_empty()
    );
    let mut total = inventory_totals(player);
    for slot in 0..chest.size() {
        add_stack(&mut total, &chest.get_stack(slot));
    }
    for entity in world.entities.load().iter() {
        if let Some(item) = entity.get_item_entity() {
            add_stack(&mut total, &item.get_item_stack().lock().unwrap());
        }
    }
    assert_eq!(
        total,
        BTreeMap::from([
            (Item::DIRT.id, 35 * 64),
            (Item::STONE.id, 80),
            (Item::OAK_LOG.id, 8),
            (Item::APPLE.id, 3),
            (Item::BREAD.id, 2),
        ])
    );
    server.shutdown().await;
    Ok(())
}
