package org.patchbukkit.bootstrap;

import com.google.protobuf.BoolValue;
import io.papermc.paper.threadedregions.scheduler.ScheduledTask;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.RejectedExecutionException;
import java.util.function.Consumer;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.bukkit.plugin.IllegalPluginAccessException;
import org.bukkit.plugin.Plugin;
import patchbukkit.bridge.NativeBridgeFfi;
import patchbukkit.scheduler.TaskKey;
import patchbukkit.scheduler.TaskKind;
import patchbukkit.scheduler.TaskRequest;

/** The host holds task IDs only. Callback references and cancellation states stay in the JVM. */
public final class FoliaTasks implements ScheduledTask {
    static final boolean NATIVE = Boolean.getBoolean("patchbukkit.folia-native-region-tasks");
    private static final boolean TRACE = Boolean.getBoolean("patchbukkit.folia-trace");
    private static final Logger LOGGER = Logger.getLogger("PatchBukkit");
    private static final int MAX_PENDING = 65_536;
    private static final Object LOCK = new Object();
    private static final Map<Plugin, Long> GENERATIONS = new IdentityHashMap<>();
    private static final Map<Integer, FoliaTasks> TASKS = new HashMap<>();
    private static Map<FoliaTasks, TaskRequest> bootstrap = new LinkedHashMap<>();
    private static final ThreadLocal<FoliaTasks> CURRENT = new ThreadLocal<>();
    private static int nextHandler;
    private static long nextGeneration;
    private static boolean stopping;

    private final Plugin plugin;
    private final TaskKey key;
    private final TaskKind kind;
    private final boolean repeating;
    private final long submitted = System.nanoTime();
    private Consumer<ScheduledTask> callback;
    private Runnable retired;
    private ExecutionState state = ExecutionState.IDLE;

    private FoliaTasks(Plugin plugin, TaskKey key, TaskRequest.Builder request,
                       Consumer<ScheduledTask> callback, Runnable retired) {
        this.plugin = plugin;
        this.key = key;
        this.kind = request.getKind();
        this.repeating = request.getPeriod() != 0;
        this.callback = callback;
        this.retired = retired;
    }

    public static void enable(Plugin plugin) {
        if (!NATIVE) return;
        synchronized (LOCK) {
            if (!stopping && !GENERATIONS.containsKey(plugin)) GENERATIONS.put(plugin, ++nextGeneration);
        }
    }

    public static void disable(Plugin plugin) {
        if (!NATIVE || plugin == null) return;
        Long generation;
        synchronized (LOCK) { generation = GENERATIONS.remove(plugin); }
        if (generation != null) cancelTasks(plugin, null, generation);
    }

    // The Rust ticker is already running while Paper initializes worlds and enables plugins.
    static void startTickTasks() {
        if (!NATIVE) return;
        Map<FoliaTasks, TaskRequest> pending;
        synchronized (LOCK) {
            if (bootstrap == null) return;
            pending = bootstrap;
            bootstrap = null;
        }
        for (var entry : pending.entrySet()) {
            FoliaTasks task = entry.getKey();
            if (task.isCancelled()) continue;
            try {
                task.schedule(entry.getValue(), true);
            } catch (RejectedExecutionException rejected) {
                LOGGER.log(Level.WARNING, "Rejected startup task for " + task.plugin.getName(), rejected);
            }
        }
    }

    static void shutdown() {
        if (!NATIVE) return;
        synchronized (LOCK) {
            stopping = true;
            GENERATIONS.clear();
        }
        cancelTasks(null, null);
        if (TRACE) {
            int remaining;
            synchronized (LOCK) { remaining = TASKS.size(); }
            LOGGER.info("Folia shutdown: remaining callback references=" + remaining);
        }
    }

    static void cancelTasks(Plugin owner, TaskKind kind) {
        cancelTasks(owner, kind, null);
    }

    private static void cancelTasks(Plugin owner, TaskKind kind, Long generation) {
        ArrayList<FoliaTasks> pending = new ArrayList<>();
        synchronized (LOCK) {
            for (FoliaTasks task : TASKS.values()) {
                if ((owner == null || task.plugin == owner) && (kind == null || task.kind == kind)
                    && (generation == null || task.key.getGeneration() == generation)) pending.add(task);
            }
        }
        for (FoliaTasks task : pending) task.cancel();
    }

    static ScheduledTask submit(Plugin plugin, TaskRequest.Builder request, Consumer<ScheduledTask> callback,
                                Runnable retired, long delay, long period) {
        Objects.requireNonNull(plugin, "plugin");
        Objects.requireNonNull(callback, "task");
        if (delay < 0 || (request.getKind() != TaskKind.ASYNC && delay == 0) || period < 0) {
            throw new IllegalArgumentException("Invalid delay or period");
        }
        if (!plugin.isEnabled()) throw new IllegalPluginAccessException("Cannot schedule for a disabled plugin");
        FoliaTasks task;
        synchronized (LOCK) {
            Long generation = GENERATIONS.get(plugin);
            if (stopping || generation == null) throw new IllegalPluginAccessException("Plugin is stopping");
            FoliaTasks caller = CURRENT.get();
            if (caller != null && caller.plugin == plugin && caller.key.getGeneration() != generation) {
                throw new IllegalPluginAccessException("Task belongs to an earlier plugin generation");
            }
            if (TASKS.size() >= MAX_PENDING || nextHandler == Integer.MAX_VALUE) {
                throw new RejectedExecutionException("Native task limit reached");
            }
            TaskKey key = TaskKey.newBuilder().setHandler(++nextHandler).setGeneration(generation).build();
            request.setKey(key).setDelay(delay).setPeriod(period);
            task = new FoliaTasks(plugin, key, request, callback, retired);
            TASKS.put(key.getHandler(), task);
            if (bootstrap != null && task.kind != TaskKind.ASYNC) {
                bootstrap.put(task, request.build());
                return task;
            }
        }
        return task.schedule(request.build(), false);
    }

    private ScheduledTask schedule(TaskRequest request, boolean buffered) {
        boolean accepted = false;
        try {
            BoolValue response = NativeBridgeFfi.scheduleFoliaTask(request);
            if (response == null) throw new IllegalStateException("Native scheduler unavailable");
            accepted = response.getValue();
            if (!accepted) {
                if (kind == TaskKind.ENTITY) {
                    // An onEnable caller already received an accepted handle.
                    if (buffered) dispatch(key.getHandler(), key.getGeneration(), true);
                    return null;
                }
                throw new RejectedExecutionException("Native " + kind + " task rejected");
            }
            if (isCancelled()) cancelNative();
            return this;
        } finally {
            // A response can fail after Rust has already started the callback.
            if (!accepted) cancel();
        }
    }

    /** Synchronous JNI callback. A false result releases the Rust binding. */
    public static boolean dispatch(int handler, long generation, boolean retire) {
        FoliaTasks task;
        synchronized (LOCK) {
            task = TASKS.get(handler);
            if (task == null || task.key.getGeneration() != generation || task.state != ExecutionState.IDLE) return false;
            if (stopping || !Objects.equals(GENERATIONS.get(task.plugin), generation)) {
                task.release(ExecutionState.CANCELLED);
                return false;
            }
            task.state = ExecutionState.RUNNING;
        }
        FoliaTasks previous = CURRENT.get();
        CURRENT.set(task);
        Thread thread = Thread.currentThread();
        ClassLoader priorLoader = thread.getContextClassLoader();
        try {
            thread.setContextClassLoader(task.plugin.getClass().getClassLoader());
            if (TRACE) LOGGER.info("Folia dispatch handler=" + handler + " generation=" + generation + " kind="
                + task.kind + " retired=" + retire + " thread=" + thread.getName() + " nsSinceSubmit="
                + (System.nanoTime() - task.submitted));
            if (retire) {
                if (task.retired != null) task.retired.run();
            } else {
                task.callback.accept(task);
            }
        } catch (Throwable failure) {
            task.plugin.getLogger().log(Level.WARNING, "Folia task failed for " + task.plugin.getName(), failure);
        } finally {
            thread.setContextClassLoader(priorLoader);
            if (previous == null) CURRENT.remove(); else CURRENT.set(previous);
            synchronized (LOCK) {
                if (retire || task.state == ExecutionState.CANCELLED_RUNNING) task.release(ExecutionState.CANCELLED);
                else if (!task.repeating) task.release(ExecutionState.FINISHED);
                else if (stopping || !Objects.equals(GENERATIONS.get(task.plugin), generation)) task.release(ExecutionState.CANCELLED);
                else task.state = ExecutionState.IDLE;
            }
        }
        return task.getExecutionState() == ExecutionState.IDLE;
    }

    public static TaskKind current() {
        FoliaTasks task = CURRENT.get();
        return task == null ? null : task.kind;
    }

    public static void requireWritable() {
        if (NATIVE && CURRENT.get() != null) {
            throw new IllegalStateException("Native Folia callbacks are read-only");
        }
    }

    public static void requireMirrorAccess() {
        if (NATIVE && CURRENT.get() != null) {
            throw new IllegalStateException("This getter updates shared Paper state and cannot run in a native Folia callback");
        }
    }

    private void release(ExecutionState terminal) {
        TASKS.remove(key.getHandler());
        if (bootstrap != null) bootstrap.remove(this);
        callback = null;
        retired = null;
        state = terminal;
    }

    @Override public Plugin getOwningPlugin() { return plugin; }
    @Override public boolean isRepeatingTask() { return repeating; }
    @Override public ExecutionState getExecutionState() { synchronized (LOCK) { return state; } }

    private void cancelNative() {
        try {
            NativeBridgeFfi.cancelFoliaTask(key);
        } catch (RuntimeException failure) {
            // Java's terminal state still prevents dispatch if host cleanup fails.
            LOGGER.log(Level.WARNING, "Native Folia cancellation failed for " + plugin.getName(), failure);
        }
    }

    @Override
    public CancelledState cancel() {
        CancelledState result;
        synchronized (LOCK) {
            switch (state) {
                case FINISHED: return CancelledState.ALREADY_EXECUTED;
                case CANCELLED: return CancelledState.CANCELLED_ALREADY;
                case CANCELLED_RUNNING: return CancelledState.NEXT_RUNS_CANCELLED_ALREADY;
                case RUNNING:
                    if (!repeating) return CancelledState.RUNNING;
                    state = ExecutionState.CANCELLED_RUNNING;
                    result = CancelledState.NEXT_RUNS_CANCELLED;
                    break;
                default:
                    release(ExecutionState.CANCELLED);
                    result = CancelledState.CANCELLED_BY_CALLER;
            }
        }
        cancelNative();
        return result;
    }
}
