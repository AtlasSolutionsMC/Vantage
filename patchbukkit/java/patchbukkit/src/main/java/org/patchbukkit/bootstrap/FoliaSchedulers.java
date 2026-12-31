package org.patchbukkit.bootstrap;

import io.papermc.paper.math.Position;
import io.papermc.paper.threadedregions.scheduler.AsyncScheduler;
import io.papermc.paper.threadedregions.scheduler.EntityScheduler;
import io.papermc.paper.threadedregions.scheduler.FoliaGlobalRegionScheduler;
import io.papermc.paper.threadedregions.scheduler.RegionScheduler;
import io.papermc.paper.threadedregions.scheduler.ScheduledTask;
import java.util.List;
import java.util.Objects;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;
import net.bytebuddy.asm.Advice;
import net.bytebuddy.implementation.MethodDelegation;
import net.bytebuddy.implementation.bind.annotation.This;
import net.bytebuddy.matcher.ElementMatchers;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.craftbukkit.CraftRegionAccessor;
import org.bukkit.craftbukkit.CraftServer;
import org.bukkit.craftbukkit.CraftWorld;
import org.bukkit.craftbukkit.CraftWorldBorder;
import org.bukkit.craftbukkit.boss.CraftBossBar;
import org.bukkit.craftbukkit.attribute.CraftAttributeInstance;
import org.bukkit.craftbukkit.block.CraftBlock;
import org.bukkit.craftbukkit.block.CraftBlockState;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.craftbukkit.entity.CraftHumanEntity;
import org.bukkit.craftbukkit.entity.CraftLivingEntity;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.craftbukkit.inventory.CraftEntityEquipment;
import org.bukkit.craftbukkit.inventory.CraftInventory;
import org.bukkit.craftbukkit.inventory.CraftInventoryPlayer;
import org.bukkit.entity.Entity;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.java.JavaPlugin;
import org.patchbukkit.bridge.BridgeUtils;
import org.patchbukkit.bridge.NativeFastPathFfi;
import patchbukkit.bridge.NativeBridgeFfi;
import patchbukkit.scheduler.OwnershipQuery;
import patchbukkit.scheduler.TaskKind;
import patchbukkit.scheduler.TaskRequest;

/** Replaces the scheduler entry points, leaving Paper's heartbeat for compatibility work only. */
public final class FoliaSchedulers {
    private static final String SOURCE = "FoliaSchedulers";
    private static final RegionScheduler REGION = new Region();
    private static final FoliaGlobalRegionScheduler GLOBAL = new Global();
    private static final AsyncScheduler ASYNC = new Async();
    private static final List<Class<?>> GUARDED = List.of(CraftServer.class, CraftWorld.class, CraftRegionAccessor.class,
        CraftWorldBorder.class, CraftBlock.class, CraftBlockState.class, CraftEntity.class, CraftLivingEntity.class,
        CraftHumanEntity.class, CraftPlayer.class, CraftInventory.class, CraftInventoryPlayer.class,
        CraftEntityEquipment.class, CraftAttributeInstance.class, CraftBossBar.class);

    private FoliaSchedulers() {}

    static void patch() {
        if (!FoliaTasks.NATIVE) return;
        BridgePatcher.register(CraftServer.class, SOURCE, builder -> builder
            // Server's inherited Block overload delegates to Location. Redefinition cannot add an override.
            .method(ElementMatchers.isDeclaredBy(CraftServer.class).and(ElementMatchers.namedOneOf(
                "getRegionScheduler", "getGlobalRegionScheduler", "getAsyncScheduler",
                "isOwnedByCurrentRegion", "isGlobalTickThread"))).intercept(MethodDelegation.to(ServerAccess.class)));
        BridgePatcher.register(CraftEntity.class, SOURCE, builder -> builder
            .method(ElementMatchers.named("getScheduler")).intercept(MethodDelegation.to(EntityAccess.class)));
        BridgePatcher.register(JavaPlugin.class, SOURCE, builder -> builder.visit(Advice.to(Lifecycle.class)
            .on(ElementMatchers.named("setEnabled").and(ElementMatchers.takesArguments(boolean.class)))));
        // Some getters build and register mirrors. Permit only the audited callback surface.
        for (Class<?> type : GUARDED) {
            BridgePatcher.register(type, SOURCE, builder -> builder.visit(Advice.to(WriteGuard.class).on(
                ElementMatchers.isMethod().and(ElementMatchers.isPublic()).and(ElementMatchers.not(ElementMatchers.namedOneOf(
                    "getServer", "getHandle", "getName", "getKey", "getUID", "getUniqueId", "getEntityId", "getType",
                    "equals", "hashCode", "toString", "getLogger", "getPluginManager", "getServicesManager",
                    "getVersion", "getBukkitVersion", "getMinecraftVersion", "isStopping", "isPrimaryThread",
                    "getScheduler", "getRegionScheduler", "getGlobalRegionScheduler", "getAsyncScheduler",
                    "isOwnedByCurrentRegion", "isGlobalTickThread", "getCurrentTick", "getWorld", "getWorlds",
                    "getLocation", "getVelocity", "getTime", "getFullTime", "hasStorm", "isThundering",
                    "getEnvironment", "getMinHeight", "getMaxHeight", "getBlockAt", "getBlockState", "getBlockData",
                    "at", "getCraftWorld", "getLevel", "getPosition", "getX", "getY", "getZ", "isChunkLoaded",
                    "getBiome", "getHighestBlockYAt", "getLightLevel", "getLightFromSky", "getLightFromBlocks"))))));
        }
        BridgePatcher.register(NativeBridgeFfi.class, SOURCE, builder -> builder.visit(Advice.to(WriteGuard.class).on(
            ElementMatchers.isMethod().and(ElementMatchers.isPublic()).and(ElementMatchers.not(
                ElementMatchers.nameStartsWith("get").or(ElementMatchers.nameStartsWith("is"))
                    .or(ElementMatchers.namedOneOf("sendLog", "sendMessage", "ownsFoliaTarget", "scheduleFoliaTask", "cancelFoliaTask")))))));
        BridgePatcher.register(NativeFastPathFfi.class, SOURCE, builder -> builder.visit(Advice.to(WriteGuard.class).on(
            ElementMatchers.namedOneOf("setBlockStateId", "loadChunk", "teleportEntity", "setEntityVelocity"))));
    }

    static void verify() {
        if (!FoliaTasks.NATIVE) return;
        for (Class<?> type : GUARDED) PluginCompatibilityFilter.requirePatch(type, SOURCE);
        PluginCompatibilityFilter.requirePatch(JavaPlugin.class, SOURCE);
        PluginCompatibilityFilter.requirePatch(NativeBridgeFfi.class, SOURCE);
        PluginCompatibilityFilter.requirePatch(NativeFastPathFfi.class, SOURCE);
        PluginCompatibilityFilter.requirePatch(CraftWorld.class, "WorldBridge");
        PluginCompatibilityFilter.requirePatch(net.minecraft.world.level.Level.class, "WorldBridge");
    }

    public static final class WriteGuard {
        @Advice.OnMethodEnter
        public static void enter() { FoliaTasks.requireWritable(); }
    }

    public static final class Lifecycle {
        @Advice.OnMethodEnter
        public static void enter(@Advice.This JavaPlugin plugin, @Advice.Argument(0) boolean enabled) {
            if (enabled) FoliaTasks.enable(plugin); else FoliaTasks.disable(plugin);
        }
    }

    public static final class EntityAccess {
        public static EntityScheduler getScheduler(@This CraftEntity entity) { return new BoundEntity(entity); }
    }

    public static final class ServerAccess {
        public static RegionScheduler getRegionScheduler() { return REGION; }
        public static FoliaGlobalRegionScheduler getGlobalRegionScheduler() { return GLOBAL; }
        public static AsyncScheduler getAsyncScheduler() { return ASYNC; }
        public static boolean isGlobalTickThread() { return FoliaTasks.current() == TaskKind.GLOBAL; }

        public static boolean isOwnedByCurrentRegion(World world, Position pos) {
            return isOwnedByCurrentRegion(world, pos, 0);
        }
        public static boolean isOwnedByCurrentRegion(World world, Position pos, int radius) {
            return isOwnedByCurrentRegion(world, pos.blockX() >> 4, pos.blockZ() >> 4, radius);
        }
        public static boolean isOwnedByCurrentRegion(Location loc) {
            return isOwnedByCurrentRegion(loc, 0);
        }
        public static boolean isOwnedByCurrentRegion(Location loc, int radius) {
            return isOwnedByCurrentRegion(loc.getWorld(), loc.getBlockX() >> 4, loc.getBlockZ() >> 4, radius);
        }
        public static boolean isOwnedByCurrentRegion(World world, int x, int z) {
            return isOwnedByCurrentRegion(world, x, z, x, z);
        }
        public static boolean isOwnedByCurrentRegion(World world, int x, int z, int radius) {
            if (radius < 0 || x < Integer.MIN_VALUE + radius || z < Integer.MIN_VALUE + radius
                || x > Integer.MAX_VALUE - radius || z > Integer.MAX_VALUE - radius) return false;
            return isOwnedByCurrentRegion(world, x - radius, z - radius, x + radius, z + radius);
        }
        public static boolean isOwnedByCurrentRegion(World world, int minX, int minZ, int maxX, int maxZ) {
            if (world == null || minX > maxX || minZ > maxZ) return false;
            return owns(OwnershipQuery.newBuilder().setTarget(BridgeUtils.convertUuid(world.getUID()))
                .setMinX(minX).setMinZ(minZ).setMaxX(maxX).setMaxZ(maxZ));
        }
        public static boolean isOwnedByCurrentRegion(Entity entity) {
            if (!(entity instanceof CraftEntity craft) || craft.taskScheduler.isRetired()) return false;
            return owns(OwnershipQuery.newBuilder().setTarget(BridgeUtils.convertUuid(entity.getUniqueId()))
                .setEntityId(incarnation(craft)));
        }

        private static boolean owns(OwnershipQuery.Builder query) {
            if (FoliaTasks.current() == TaskKind.ASYNC || isGlobalTickThread()) return false;
            var reply = NativeBridgeFfi.ownsFoliaTarget(query.build());
            return reply != null && reply.getValue();
        }
    }

    private static Consumer<ScheduledTask> wrap(Runnable run) {
        Objects.requireNonNull(run, "task");
        return task -> run.run();
    }

    private static long positive(long period) {
        if (period <= 0) throw new IllegalArgumentException("Period must be positive");
        return period;
    }

    private static final class Global extends FoliaGlobalRegionScheduler {
        @Override public ScheduledTask runDelayed(Plugin plugin, Consumer<ScheduledTask> task, long delay) {
            return FoliaTasks.submit(plugin, TaskRequest.newBuilder().setKind(TaskKind.GLOBAL), task, null, delay, 0);
        }
        @Override public ScheduledTask runAtFixedRate(Plugin plugin, Consumer<ScheduledTask> task, long delay, long period) {
            return FoliaTasks.submit(plugin, TaskRequest.newBuilder().setKind(TaskKind.GLOBAL), task, null, delay, positive(period));
        }
        @Override public void cancelTasks(Plugin plugin) {
            FoliaTasks.cancelTasks(Objects.requireNonNull(plugin), TaskKind.GLOBAL);
        }
    }

    private static final class Region implements RegionScheduler {
        private TaskRequest.Builder at(World world, int x, int z) {
            return TaskRequest.newBuilder().setKind(TaskKind.REGION).setTarget(BridgeUtils.convertUuid(world.getUID()))
                .setChunkX(x).setChunkZ(z);
        }
        @Override public void execute(Plugin plugin, World world, int x, int z, Runnable task) {
            run(plugin, world, x, z, wrap(task));
        }
        @Override public ScheduledTask run(Plugin plugin, World world, int x, int z, Consumer<ScheduledTask> task) {
            return runDelayed(plugin, world, x, z, task, 1);
        }
        @Override public ScheduledTask runDelayed(Plugin plugin, World world, int x, int z, Consumer<ScheduledTask> task, long delay) {
            return FoliaTasks.submit(plugin, at(world, x, z), task, null, delay, 0);
        }
        @Override public ScheduledTask runAtFixedRate(Plugin plugin, World world, int x, int z, Consumer<ScheduledTask> task,
                                                       long delay, long period) {
            return FoliaTasks.submit(plugin, at(world, x, z), task, null, delay, positive(period));
        }
    }

    private static int incarnation(CraftEntity entity) {
        // The Bukkit getter looks up the latest UUID, even after this handle has retired.
        return entity.getHandle().getId();
    }

    private record BoundEntity(CraftEntity entity) implements EntityScheduler {
        private TaskRequest.Builder target() {
            return TaskRequest.newBuilder().setKind(TaskKind.ENTITY).setTarget(BridgeUtils.convertUuid(entity.getUniqueId()))
                .setEntityId(incarnation(entity));
        }
        @Override public boolean execute(Plugin plugin, Runnable run, Runnable retired, long delay) {
            return runDelayed(plugin, wrap(run), retired, Math.max(1, delay)) != null;
        }
        @Override public ScheduledTask run(Plugin plugin, Consumer<ScheduledTask> task, Runnable retired) {
            return runDelayed(plugin, task, retired, 1);
        }
        @Override public ScheduledTask runDelayed(Plugin plugin, Consumer<ScheduledTask> task, Runnable retired, long delay) {
            if (entity.taskScheduler.isRetired()) return null;
            return FoliaTasks.submit(plugin, target(), task, retired, delay, 0);
        }
        @Override public ScheduledTask runAtFixedRate(Plugin plugin, Consumer<ScheduledTask> task, Runnable retired,
                                                        long delay, long period) {
            if (entity.taskScheduler.isRetired()) return null;
            return FoliaTasks.submit(plugin, target(), task, retired, delay, positive(period));
        }
    }

    private static final class Async implements AsyncScheduler {
        @Override public ScheduledTask runNow(Plugin plugin, Consumer<ScheduledTask> task) {
            return runDelayed(plugin, task, 0, TimeUnit.NANOSECONDS);
        }
        @Override public ScheduledTask runDelayed(Plugin plugin, Consumer<ScheduledTask> task, long delay, TimeUnit unit) {
            return FoliaTasks.submit(plugin, TaskRequest.newBuilder().setKind(TaskKind.ASYNC), task, null, unit.toNanos(delay), 0);
        }
        @Override public ScheduledTask runAtFixedRate(Plugin plugin, Consumer<ScheduledTask> task, long delay, long period, TimeUnit unit) {
            return FoliaTasks.submit(plugin, TaskRequest.newBuilder().setKind(TaskKind.ASYNC), task, null,
                unit.toNanos(delay), unit.toNanos(positive(period)));
        }
        @Override public void cancelTasks(Plugin plugin) {
            FoliaTasks.cancelTasks(Objects.requireNonNull(plugin), TaskKind.ASYNC);
        }
    }
}
