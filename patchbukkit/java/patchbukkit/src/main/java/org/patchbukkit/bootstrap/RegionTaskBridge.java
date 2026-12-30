package org.patchbukkit.bootstrap;

import io.papermc.paper.threadedregions.scheduler.ScheduledTask;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.util.HashMap;
import java.util.Map;
import java.util.Objects;
import java.util.UUID;
import java.util.WeakHashMap;
import java.util.function.Consumer;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.bytebuddy.asm.Advice;
import net.bytebuddy.matcher.ElementMatchers;
import org.bukkit.World;
import org.bukkit.plugin.IllegalPluginAccessException;
import org.bukkit.plugin.Plugin;

import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

/** Opt-in serial callbacks at the host tick boundary. No parallel world access is granted. */
public final class RegionTaskBridge {
    private static final Logger LOGGER = Logger.getLogger("PatchBukkit");
    private static final Map<Integer, Task> TASKS = new HashMap<>();
    private static final Map<Plugin, Boolean> ELIGIBLE = new WeakHashMap<>();
    private static MethodHandle schedule, cancel;
    private static int nextHandler;
    private static boolean stopping;

    private RegionTaskBridge() {}

    public static synchronized boolean init(long scheduleAddress, long cancelAddress) {
        if (!Boolean.getBoolean("patchbukkit.folia-native-region-tasks")) return false;
        Linker linker = Linker.nativeLinker();
        schedule = linker.downcallHandle(MemorySegment.ofAddress(scheduleAddress),
            FunctionDescriptor.of(JAVA_LONG, JAVA_INT, JAVA_LONG, JAVA_LONG, JAVA_INT, JAVA_INT, JAVA_LONG));
        cancel = linker.downcallHandle(MemorySegment.ofAddress(cancelAddress), FunctionDescriptor.ofVoid(JAVA_LONG));
        stopping = false;
        return true;
    }

    static void patch() {
        if (schedule == null) return;
        BridgePatcher.registerByName("io.papermc.paper.threadedregions.scheduler.FallbackRegionScheduler",
            "RegionTaskBridge", builder -> builder
                .visit(Advice.to(ExecuteAdvice.class).on(ElementMatchers.named("execute")))
                .visit(Advice.to(ScheduleAdvice.class).on(ElementMatchers.named("run")
                    .or(ElementMatchers.named("runDelayed")).or(ElementMatchers.named("runAtFixedRate")))));
    }

    public static class ExecuteAdvice {
        @Advice.OnMethodEnter(skipOn = Advice.OnNonDefaultValue.class)
        public static boolean enter(@Advice.AllArguments Object[] args) {
            return RegionTaskBridge.submit("execute", args) != null;
        }
    }

    public static class ScheduleAdvice {
        @Advice.OnMethodEnter(skipOn = Advice.OnNonDefaultValue.class)
        public static ScheduledTask enter(@Advice.Origin("#m") String method, @Advice.AllArguments Object[] args) {
            return RegionTaskBridge.submit(method, args);
        }

        @Advice.OnMethodExit
        public static void exit(@Advice.Enter ScheduledTask task, @Advice.Return(readOnly = false) ScheduledTask result) {
            if (task != null) result = task;
        }
    }

    public static ScheduledTask submit(String method, Object[] args) {
        Plugin owner = (Plugin) Objects.requireNonNull(args[0]);
        World world = (World) Objects.requireNonNull(args[1]);
        Object action = Objects.requireNonNull(args[4]);
        long delay = args.length > 5 ? (long) args[5] : 1;
        long period = args.length > 6 ? (long) args[6] : 0;
        if (delay <= 0 || (args.length > 6 && period <= 0)) throw new IllegalArgumentException("Invalid region task interval");
        @SuppressWarnings("unchecked")
        Consumer<ScheduledTask> callback = method.equals("execute")
            ? task -> ((Runnable) action).run() : (Consumer<ScheduledTask>) action;
        UUID id = world.getUID();
        synchronized (TASKS) {
            if (stopping || !owner.isEnabled()) throw new IllegalPluginAccessException("Plugin is disabled");
            if (!ELIGIBLE.computeIfAbsent(owner, PluginCompatibilityFilter::declaresFoliaSupport)) return null;
            if (nextHandler == Integer.MAX_VALUE) throw new IllegalStateException("Region handler IDs exhausted");
            Task task = new Task(++nextHandler, owner, id, (int) args[2], (int) args[3], callback, period);
            task.arm(delay);
            TASKS.put(task.handler, task);
            return task;
        }
    }

    /** Called by the native queue after rechecking the exact world and chunk. */
    public static void dispatch(int handler, long id, boolean exists, boolean loaded) {
        synchronized (SchedulerBridge.class) {
            Task task;
            synchronized (TASKS) {
                task = TASKS.get(handler);
                if (task == null || task.nativeId != id) return;
                task.nativeId = 0;
                if (stopping || !exists || !task.owner.isEnabled()) {
                    task.cancel();
                    return;
                }
                if (!loaded) {
                    task.arm(1);
                    return;
                }
                task.state = ScheduledTask.ExecutionState.RUNNING;
            }
            Boolean previous = HeadlessPaperServer.enterPrimaryThread();
            try {
                task.callback.accept(task);
            } catch (Throwable error) {
                LOGGER.log(Level.WARNING, "Region task failed for " + task.owner.getName(), error);
            } finally {
                HeadlessPaperServer.restoreThreadState(previous);
                synchronized (TASKS) {
                    if (task.state == ScheduledTask.ExecutionState.CANCELLED_RUNNING) {
                        task.state = ScheduledTask.ExecutionState.CANCELLED;
                    } else if (task.period == 0 || stopping || !task.owner.isEnabled()) {
                        TASKS.remove(handler);
                        task.state = ScheduledTask.ExecutionState.FINISHED;
                    } else {
                        task.arm(task.period);
                    }
                }
            }
        }
    }

    static void disable(Plugin owner) {
        synchronized (TASKS) {
            if (owner == null) stopping = true;
            for (Task task : TASKS.values().toArray(Task[]::new)) {
                if (owner == null || task.owner == owner) task.cancel();
            }
            ELIGIBLE.remove(owner);
        }
    }

    private static final class Task implements ScheduledTask {
        final int handler, x, z;
        final Plugin owner;
        final UUID world;
        final Consumer<ScheduledTask> callback;
        final long period;
        long nativeId;
        volatile ExecutionState state = ExecutionState.IDLE;

        Task(int handler, Plugin owner, UUID world, int x, int z, Consumer<ScheduledTask> callback, long period) {
            this.handler = handler;
            this.owner = owner;
            this.world = world;
            this.x = x;
            this.z = z;
            this.callback = callback;
            this.period = period;
        }

        void arm(long delay) {
            try {
                nativeId = (long) schedule.invokeExact(handler, world.getMostSignificantBits(),
                    world.getLeastSignificantBits(), x, z, delay);
                if (nativeId == 0) throw new IllegalStateException("Region task rejected");
                state = ExecutionState.IDLE;
            } catch (Throwable error) {
                TASKS.remove(handler);
                state = ExecutionState.CANCELLED;
                throw new IllegalStateException("Region task submission failed", error);
            }
        }

        public Plugin getOwningPlugin() { return owner; }
        public boolean isRepeatingTask() { return period != 0; }
        public ExecutionState getExecutionState() { return state; }

        public CancelledState cancel() {
            synchronized (TASKS) {
                switch (state) {
                    case FINISHED: return CancelledState.ALREADY_EXECUTED;
                    case CANCELLED: return CancelledState.CANCELLED_ALREADY;
                    case CANCELLED_RUNNING: return CancelledState.NEXT_RUNS_CANCELLED_ALREADY;
                    case RUNNING:
                        if (period == 0) return CancelledState.RUNNING;
                        TASKS.remove(handler);
                        state = ExecutionState.CANCELLED_RUNNING;
                        return CancelledState.NEXT_RUNS_CANCELLED;
                    default:
                        TASKS.remove(handler);
                        state = ExecutionState.CANCELLED;
                        if (nativeId != 0) {
                            try { RegionTaskBridge.cancel.invokeExact(nativeId); }
                            catch (Throwable error) { throw new IllegalStateException("Region cancellation failed", error); }
                        }
                        return CancelledState.CANCELLED_BY_CALLER;
                }
            }
        }
    }
}
