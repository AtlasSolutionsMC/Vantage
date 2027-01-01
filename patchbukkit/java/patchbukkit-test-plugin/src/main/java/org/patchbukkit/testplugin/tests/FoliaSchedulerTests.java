package org.patchbukkit.testplugin.tests;

import io.papermc.paper.threadedregions.scheduler.AsyncScheduler;
import io.papermc.paper.threadedregions.scheduler.EntityScheduler;
import io.papermc.paper.threadedregions.scheduler.GlobalRegionScheduler;
import io.papermc.paper.threadedregions.scheduler.RegionScheduler;
import io.papermc.paper.threadedregions.scheduler.ScheduledTask;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.entity.Entity;
import org.bukkit.plugin.java.JavaPlugin;
import org.patchbukkit.testplugin.ConformanceTest;
import org.patchbukkit.testplugin.TestCategory;

import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;

import static org.patchbukkit.testplugin.TestAssertions.*;

public final class FoliaSchedulerTests {

    private final JavaPlugin plugin;
    private final Location location;
    private final Entity entity;

    public FoliaSchedulerTests(JavaPlugin plugin, Location location, Entity entity) {
        this.plugin = plugin;
        this.location = location;
        this.entity = entity;
    }

    // The normal suite waits inside a command, which can hold the host tick permit.
    // Exercise native callbacks outside that command and leave a pending task for teardown.
    public static void verifyNativeRegionCallbacks(JavaPlugin plugin) {
        Bukkit.getRegionScheduler().execute(plugin, Bukkit.getWorlds().getFirst(), 0, 0, () -> checkCallbacks(plugin));
    }

    private static void checkCallbacks(JavaPlugin plugin) {
        var scheduler = Bukkit.getRegionScheduler();
        var world = Bukkit.getWorlds().getFirst();
        var order = new java.util.ArrayList<Integer>();
        var cancelled = scheduler.runDelayed(plugin, world, 0, 0, task -> order.add(-1), 2);
        cancelled.cancel();
        scheduler.run(plugin, world, 0, 0, task -> order.add(1));
        scheduler.run(plugin, world, 0, 0, task -> order.add(2));
        scheduler.runAtFixedRate(plugin, world, 0, 0, task -> {
            order.add(3);
            if (order.size() >= 4) task.cancel();
        }, 2, 2);
        scheduler.runDelayed(plugin, world, 0, 0, task -> {
            if (!order.equals(java.util.List.of(1, 2, 3, 3)) || !cancelled.isCancelled()
                    || !task.getClass().getName().equals("org.patchbukkit.bootstrap.FoliaTasks")) {
                throw new AssertionError("Region callback order or owner: " + order + " " + task.getClass());
            }
            plugin.getLogger().info("Native region FIFO, cancellation and repeat passed: " + order);
        }, 10);
        scheduler.runDelayed(plugin, world, 0, 0, task -> {
            throw new AssertionError("Unloaded plugin received a callback");
        }, 72000);
    }

    @ConformanceTest(name = "Folia AsyncScheduler.runNow executes task", category = TestCategory.SCHEDULER)
    public void testAsyncSchedulerRunNow() throws InterruptedException {
        AsyncScheduler async = Bukkit.getAsyncScheduler();
        assertNotNull(async, "Bukkit.getAsyncScheduler()");
        CountDownLatch latch = new CountDownLatch(1);
        AtomicBoolean ran = new AtomicBoolean(false);
        async.runNow(plugin, task -> {
            ran.set(true);
            latch.countDown();
        });
        assertTrue(latch.await(5, TimeUnit.SECONDS) && ran.get(),
            "AsyncScheduler.runNow task must execute within 5s");
    }

    @ConformanceTest(name = "Folia GlobalRegionScheduler.run executes task", category = TestCategory.SCHEDULER)
    public void testGlobalRegionSchedulerRun() throws InterruptedException {
        GlobalRegionScheduler global = Bukkit.getGlobalRegionScheduler();
        assertNotNull(global, "Bukkit.getGlobalRegionScheduler()");
        CountDownLatch latch = new CountDownLatch(1);
        AtomicBoolean ran = new AtomicBoolean(false);
        global.run(plugin, task -> {
            ran.set(true);
            latch.countDown();
        });
        assertTrue(latch.await(5, TimeUnit.SECONDS) && ran.get(),
            "GlobalRegionScheduler.run task must execute within 5s");
    }

    @ConformanceTest(name = "Folia RegionScheduler.run executes task", category = TestCategory.SCHEDULER)
    public void testRegionSchedulerRun() throws InterruptedException {
        RegionScheduler region = Bukkit.getRegionScheduler();
        assertNotNull(region, "Bukkit.getRegionScheduler()");
        CountDownLatch latch = new CountDownLatch(1);
        AtomicBoolean ran = new AtomicBoolean(false);
        region.run(plugin, location, task -> {
            ran.set(Bukkit.isOwnedByCurrentRegion(location) && Bukkit.isOwnedByCurrentRegion(location.getBlock())
                && location.getBlock().getType() != null);
            latch.countDown();
        });
        assertTrue(latch.await(5, TimeUnit.SECONDS) && ran.get(),
            "RegionScheduler.run task must execute within 5s");
    }

    @ConformanceTest(name = "Folia RegionScheduler.runDelayed executes after delay", category = TestCategory.SCHEDULER)
    public void testRegionSchedulerRunDelayed() throws InterruptedException {
        RegionScheduler region = Bukkit.getRegionScheduler();
        CountDownLatch latch = new CountDownLatch(1);
        region.runDelayed(plugin, location, task -> latch.countDown(), 20L);
        assertTrue(latch.await(8, TimeUnit.SECONDS),
            "RegionScheduler.runDelayed task must execute within 8s");
    }

    @ConformanceTest(name = "Folia EntityScheduler.run executes on entity", category = TestCategory.SCHEDULER)
    public void testEntitySchedulerRun() throws InterruptedException {
        EntityScheduler entityScheduler = entity.getScheduler();
        CountDownLatch latch = new CountDownLatch(1);
        AtomicBoolean ran = new AtomicBoolean(false);
        assertNotNull(entityScheduler.run(plugin, task -> {
            ran.set(Bukkit.isOwnedByCurrentRegion(entity) && Bukkit.isOwnedByCurrentRegion(entity.getLocation()));
            latch.countDown();
        }, latch::countDown), "Scheduling a live entity");
        assertTrue(latch.await(5, TimeUnit.SECONDS) && ran.get(), "Expected normal dispatch on the entity owner");
    }

    @ConformanceTest(name = "Folia cancellation while running prevents future executions", category = TestCategory.SCHEDULER)
    public void cancelRunningTask() throws InterruptedException {
        var global = Bukkit.getGlobalRegionScheduler();
        var calls = new AtomicInteger();
        var finished = new CountDownLatch(1);
        var repeating = global.runAtFixedRate(plugin, task -> {
            if (calls.incrementAndGet() == 2) {
                assertEquals(ScheduledTask.CancelledState.NEXT_RUNS_CANCELLED, task.cancel(), "cancel in callback");
                assertEquals(ScheduledTask.ExecutionState.CANCELLED_RUNNING, task.getExecutionState(), "running state");
                global.runDelayed(plugin, check -> finished.countDown(), 3);
            }
        }, 1, 1);
        try {
            assertTrue(finished.await(5, TimeUnit.SECONDS), "Cancellation check timed out");
            assertEquals(2, calls.get(), "Run count after cancellation");
            assertEquals(ScheduledTask.ExecutionState.CANCELLED, repeating.getExecutionState(), "terminal state");
        } finally {
            repeating.cancel();
        }
    }
}
