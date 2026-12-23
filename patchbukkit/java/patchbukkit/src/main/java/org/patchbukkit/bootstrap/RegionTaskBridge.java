package org.patchbukkit.bootstrap;

import io.papermc.paper.threadedregions.scheduler.ScheduledTask;
import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.lang.invoke.MethodHandle;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.Map;
import java.util.Objects;
import java.util.WeakHashMap;
import java.util.function.Consumer;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.bytebuddy.asm.Advice;
import net.bytebuddy.matcher.ElementMatchers;
import org.bukkit.World;
import org.bukkit.plugin.IllegalPluginAccessException;
import org.bukkit.plugin.Plugin;

/** Opt-in serial bridge for Paper's region scheduler. It grants no parallel world access. */
public final class RegionTaskBridge {
    private static final Logger LOGGER = Logger.getLogger("PatchBukkit");
    private static final Object LOCK = new Object();
    private static final Map<Integer, Task> TASKS = new HashMap<>();
    private static final Map<Plugin, Boolean> DISABLED = new WeakHashMap<>();
    private static final Map<Plugin, Boolean> FOLIA_SUPPORT = new WeakHashMap<>();
    private static long nextHandler = 1;
    private static boolean stopping;
    private static volatile Transport transport;

    interface Transport {
        long schedule(int handler, String world, int x, int z, long delay, long period);
        void cancel(long id);
    }

    private RegionTaskBridge() {}

    /** Called once when the native bridge is installed. */
    public static void init(long scheduleAddress, long cancelAddress) {
        if (!Boolean.getBoolean("patchbukkit.folia-native-region-tasks")) return;
        Linker linker = Linker.nativeLinker();
        MethodHandle schedule = linker.downcallHandle(MemorySegment.ofAddress(scheduleAddress),
            FunctionDescriptor.of(ValueLayout.JAVA_LONG, ValueLayout.JAVA_INT, ValueLayout.ADDRESS,
                ValueLayout.JAVA_LONG, ValueLayout.JAVA_INT, ValueLayout.JAVA_INT,
                ValueLayout.JAVA_LONG, ValueLayout.JAVA_LONG));
        MethodHandle cancel = linker.downcallHandle(MemorySegment.ofAddress(cancelAddress),
            FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.JAVA_LONG));
        synchronized (LOCK) { stopping = false; }
        transport = new Transport() {
            public long schedule(int handler, String world, int x, int z, long delay, long period) {
                byte[] bytes = world.getBytes(StandardCharsets.UTF_8);
                try (Arena arena = Arena.ofConfined()) {
                    MemorySegment name = arena.allocateFrom(ValueLayout.JAVA_BYTE, bytes);
                    return (long) schedule.invokeExact(handler, name, (long) bytes.length, x, z, delay, period);
                } catch (Throwable e) {
                    throw new IllegalStateException("Region scheduling failed", e);
                }
            }

            public void cancel(long id) {
                try {
                    int ignored = (int) cancel.invokeExact(id);
                } catch (Throwable e) {
                    throw new IllegalStateException("Region cancellation failed", e);
                }
            }
        };
    }

    static void setTestTransport(Transport value) {
        synchronized (LOCK) { stopping = false; }
        transport = value;
    }

    public static boolean isEnabledFor(Object owner) {
        if (transport == null || !(owner instanceof Plugin plugin)) return false;
        synchronized (FOLIA_SUPPORT) {
            return FOLIA_SUPPORT.computeIfAbsent(plugin, PluginCompatibilityFilter::declaresFoliaSupport);
        }
    }

    public static void execute(Object[] args) {
        Objects.requireNonNull(args[4], "task");
        submit((Plugin) args[0], (World) args[1], (int) args[2], (int) args[3],
            task -> ((Runnable) args[4]).run(), 1, 0);
    }

    public static ScheduledTask schedule(String method, Object[] args) {
        @SuppressWarnings("unchecked")
        Consumer<ScheduledTask> callback = (Consumer<ScheduledTask>) args[4];
        long delay = method.equals("run") ? 1 : (long) args[5];
        long period = method.equals("runAtFixedRate") ? (long) args[6] : 0;
        if (delay <= 0 || (method.equals("runAtFixedRate") && period <= 0)) {
            throw new IllegalArgumentException("Delay and period must be positive");
        }
        return submit((Plugin) args[0], (World) args[1], (int) args[2], (int) args[3], callback, delay, period);
    }

    public static void patch() {
        BridgePatcher.registerByName("io.papermc.paper.threadedregions.scheduler.FallbackRegionScheduler",
            "RegionTaskBridge", builder -> builder
                .visit(Advice.to(ExecuteAdvice.class).on(ElementMatchers.named("execute")))
                .visit(Advice.to(ScheduleAdvice.class).on(ElementMatchers.named("run")
                    .or(ElementMatchers.named("runDelayed")).or(ElementMatchers.named("runAtFixedRate")))));
    }

    public static class ExecuteAdvice {
        @Advice.OnMethodEnter(skipOn = Advice.OnNonDefaultValue.class)
        public static boolean enter(@Advice.AllArguments Object[] args) {
            if (!RegionTaskBridge.isEnabledFor(args[0])) return false;
            RegionTaskBridge.execute(args);
            return true;
        }
    }

    public static class ScheduleAdvice {
        @Advice.OnMethodEnter(skipOn = Advice.OnNonDefaultValue.class)
        public static ScheduledTask enter(@Advice.Origin("#m") String method, @Advice.AllArguments Object[] args) {
            return RegionTaskBridge.isEnabledFor(args[0]) ? RegionTaskBridge.schedule(method, args) : null;
        }

        @Advice.OnMethodExit
        public static void exit(@Advice.Enter ScheduledTask task, @Advice.Return(readOnly = false) ScheduledTask result) {
            if (task != null) result = task;
        }
    }

    private static Task submit(Plugin plugin, World world, int x, int z, Consumer<ScheduledTask> callback,
                               long delay, long period) {
        Objects.requireNonNull(plugin, "plugin");
        Objects.requireNonNull(world, "world");
        Objects.requireNonNull(callback, "callback");
        Task task = new Task(plugin, world.getName(), x, z, callback, period);
        synchronized (LOCK) {
            if (stopping || !plugin.isEnabled() || DISABLED.containsKey(plugin)) {
                throw new IllegalPluginAccessException("Plugin attempted to register task while disabled");
            }
        }
        submitGeneration(task, delay);
        return task;
    }

    private static void submitGeneration(Task task, long delay) {
        final int handler;
        synchronized (LOCK) {
            if (task.state == ScheduledTask.ExecutionState.CANCELLED) return;
            if (stopping || !task.plugin.isEnabled() || DISABLED.containsKey(task.plugin)) {
                task.state = ScheduledTask.ExecutionState.CANCELLED;
                return;
            }
            if (nextHandler > Integer.MAX_VALUE) throw new IllegalStateException("Region handler IDs exhausted");
            handler = (int) nextHandler++;
            task.handler = handler;
            task.nativeId = 0;
            TASKS.put(handler, task);
        }
        long id;
        try {
            id = transport.schedule(handler, task.world, task.x, task.z, delay, task.period);
            if (id == 0) throw new IllegalStateException("Region task rejected for world " + task.world);
        } catch (RuntimeException e) {
            synchronized (LOCK) {
                if (task.handler == handler) {
                    TASKS.remove(handler);
                    task.state = ScheduledTask.ExecutionState.CANCELLED;
                }
            }
            throw e;
        }
        boolean stale;
        synchronized (LOCK) {
            stale = task.handler != handler || TASKS.get(handler) != task;
            if (!stale) task.nativeId = id;
        }
        if (stale) transport.cancel(id);
    }

    /** Called synchronously by the host's handle-task export. */
    public static void dispatch(int handler, boolean mayRun) {
        Task task;
        synchronized (LOCK) {
            task = TASKS.get(handler);
            if (stopping || task == null || task.state != ScheduledTask.ExecutionState.IDLE) return;
        }
        if (!mayRun || !SchedulerBridge.tryRegionTask(() -> run(handler, task))) {
            defer(handler, task);
        }
    }

    private static void run(int handler, Task task) {
        synchronized (LOCK) {
            if (TASKS.get(handler) != task || task.state != ScheduledTask.ExecutionState.IDLE) return;
            task.state = ScheduledTask.ExecutionState.RUNNING;
        }
        Boolean previous = HeadlessPaperServer.enterSerialTaskThread();
        try {
            task.callback.accept(task);
        } catch (Throwable e) {
            LOGGER.log(Level.WARNING, "Region task failed for " + task.plugin.getName(), e);
        } finally {
            HeadlessPaperServer.restoreThreadState(previous);
            synchronized (LOCK) {
                if (task.state == ScheduledTask.ExecutionState.CANCELLED_RUNNING) {
                    task.state = ScheduledTask.ExecutionState.CANCELLED;
                } else if (task.period == 0) {
                    task.state = ScheduledTask.ExecutionState.FINISHED;
                    TASKS.remove(handler);
                } else {
                    task.state = ScheduledTask.ExecutionState.IDLE;
                }
            }
        }
    }

    private static void defer(int handler, Task task) {
        long old;
        synchronized (LOCK) {
            if (TASKS.get(handler) != task || task.state != ScheduledTask.ExecutionState.IDLE) return;
            TASKS.remove(handler);
            task.handler = 0;
            old = task.nativeId;
        }
        if (old != 0) transport.cancel(old);
        try {
            submitGeneration(task, 1);
        } catch (RuntimeException e) {
            LOGGER.log(Level.WARNING, "Could not defer region task", e);
        }
    }

    public static void pluginDisabled(Plugin plugin) {
        if (transport == null) return;
        ArrayList<Task> tasks = new ArrayList<>();
        synchronized (LOCK) {
            DISABLED.put(plugin, true);
            for (Task task : TASKS.values()) if (task.plugin == plugin) tasks.add(task);
        }
        cancelAll(tasks);
    }

    public static void pluginEnabled(Plugin plugin) {
        synchronized (LOCK) { DISABLED.remove(plugin); }
    }

    public static void shutdown() {
        ArrayList<Task> tasks;
        synchronized (LOCK) {
            stopping = true;
            tasks = new ArrayList<>(TASKS.values());
        }
        cancelAll(tasks);
    }

    private static void cancelAll(Iterable<Task> tasks) {
        for (Task task : tasks) {
            try {
                task.cancel();
            } catch (RuntimeException e) {
                LOGGER.log(Level.WARNING, "Could not cancel region task", e);
            }
        }
    }

    private static final class Task implements ScheduledTask {
        final Plugin plugin;
        final String world;
        final int x, z;
        final Consumer<ScheduledTask> callback;
        final long period;
        int handler;
        long nativeId;
        ExecutionState state = ExecutionState.IDLE;

        Task(Plugin plugin, String world, int x, int z, Consumer<ScheduledTask> callback, long period) {
            this.plugin = plugin;
            this.world = world;
            this.x = x;
            this.z = z;
            this.callback = callback;
            this.period = period;
        }

        public Plugin getOwningPlugin() { return plugin; }
        public boolean isRepeatingTask() { return period != 0; }
        public ExecutionState getExecutionState() { synchronized (LOCK) { return state; } }

        public CancelledState cancel() {
            long id;
            CancelledState result;
            synchronized (LOCK) {
                switch (state) {
                    case FINISHED: return CancelledState.ALREADY_EXECUTED;
                    case CANCELLED: return CancelledState.CANCELLED_ALREADY;
                    case CANCELLED_RUNNING: return CancelledState.NEXT_RUNS_CANCELLED_ALREADY;
                    case RUNNING:
                        if (period == 0) return CancelledState.RUNNING;
                        state = ExecutionState.CANCELLED_RUNNING;
                        result = CancelledState.NEXT_RUNS_CANCELLED;
                        break;
                    default:
                        state = ExecutionState.CANCELLED;
                        result = CancelledState.CANCELLED_BY_CALLER;
                }
                TASKS.remove(handler);
                handler = 0;
                id = nativeId;
                nativeId = 0;
            }
            if (id != 0) transport.cancel(id);
            return result;
        }
    }
}
