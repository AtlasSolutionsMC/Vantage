package org.patchbukkit.bootstrap;

import io.papermc.paper.threadedregions.scheduler.ScheduledTask;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.Field;
import java.lang.reflect.Proxy;
import java.time.Duration;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;
import java.util.logging.LogRecord;
import java.util.logging.Logger;
import org.bukkit.plugin.Plugin;
import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;
import patchbukkit.bridge.NativeBridgeFfi;
import patchbukkit.scheduler.TaskKind;
import patchbukkit.scheduler.TaskRequest;

import static org.junit.jupiter.api.Assertions.assertDoesNotThrow;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

class FoliaTaskLifecycleTest {
    private static String previousNative;
    private final Logger logger = Logger.getAnonymousLogger();
    private final Plugin plugin = (Plugin) Proxy.newProxyInstance(Plugin.class.getClassLoader(), new Class<?>[] {Plugin.class},
        (proxy, method, args) -> switch (method.getName()) {
            case "isEnabled" -> true;
            case "getName" -> "SchedulerLifecycleTest";
            case "getLogger" -> logger;
            default -> throw new UnsupportedOperationException(method.getName());
        });
    private final CountDownLatch entered = new CountDownLatch(1);
    private final CountDownLatch finish = new CountDownLatch(1);
    private final AtomicReference<ScheduledTask> running = new AtomicReference<>();
    private final AtomicReference<Throwable> callbackFailure = new AtomicReference<>();
    private Thread worker;
    private MethodHandle previousSchedule;
    private MethodHandle previousCancel;
    private boolean replacedSchedule;
    private boolean replacedCancel;

    @BeforeAll
    static void enableNativeTasks() {
        previousNative = System.getProperty("patchbukkit.folia-native-region-tasks");
        System.setProperty("patchbukkit.folia-native-region-tasks", "true");
        assertTrue(FoliaTasks.NATIVE, "Run this class in its own JVM, as configured for the test suite");
    }

    @AfterAll
    static void restoreNativeProperty() {
        if (previousNative == null) System.clearProperty("patchbukkit.folia-native-region-tasks");
        else System.setProperty("patchbukkit.folia-native-region-tasks", previousNative);
    }

    @AfterEach
    void cleanup() throws Exception {
        finish.countDown();
        if (worker != null) worker.join(Duration.ofSeconds(5));
        if (replacedSchedule) nativeHandle("scheduleFoliaTaskNative").set(null, previousSchedule);
        if (replacedCancel) nativeHandle("cancelFoliaTaskNative").set(null, previousCancel);
        FoliaTasks.disable(plugin);
    }

    @Test
    void failedCancellationStillDisablesEveryTask() throws Exception {
        FoliaTasks.enable(plugin);
        ScheduledTask first = FoliaTasks.submit(plugin, TaskRequest.newBuilder(), task -> {}, null, 1, 0);
        ScheduledTask second = FoliaTasks.submit(plugin, TaskRequest.newBuilder(), task -> {}, null, 1, 0);
        Field cancel = nativeHandle("cancelFoliaTaskNative");
        previousCancel = (MethodHandle) cancel.get(null);
        replacedCancel = true;
        cancel.set(null, MethodHandles.dropArguments(MethodHandles.throwException(MemorySegment.class, RuntimeException.class)
            .bindTo(new IllegalStateException("Cancellation bridge failed")), 0, MemorySegment.class, long.class, MemorySegment.class));

        assertDoesNotThrow(() -> FoliaTasks.disable(plugin));
        assertEquals(ScheduledTask.ExecutionState.CANCELLED, first.getExecutionState());
        assertEquals(ScheduledTask.ExecutionState.CANCELLED, second.getExecutionState());
    }

    @Test
    void failingRepeatReportsToPluginLoggerWithoutCancelling() {
        FoliaTasks.enable(plugin);
        var report = new AtomicReference<LogRecord>();
        logger.setFilter(record -> {
            report.set(record);
            return true;
        });
        var failure = new IllegalStateException("Intentional callback failure");
        var request = TaskRequest.newBuilder();
        ScheduledTask task = FoliaTasks.submit(plugin, request, self -> { throw failure; }, null, 1, 1);

        assertTrue(FoliaTasks.dispatch(request.getKey().getHandler(), request.getKey().getGeneration(), false));
        assertEquals(ScheduledTask.ExecutionState.IDLE, task.getExecutionState());
        assertNotNull(report.get(), "Task failures must reach the owning plugin's logger");
        assertSame(failure, report.get().getThrown());
    }

    @Test
    void failedSubmissionCancelsAnAlreadyRunningRepeat() throws Exception {
        FoliaTasks.enable(plugin);
        Field schedule = nativeHandle("scheduleFoliaTaskNative");
        previousSchedule = (MethodHandle) schedule.get(null);
        replacedSchedule = true;
        schedule.set(null, MethodHandles.lookup().findVirtual(FoliaTaskLifecycleTest.class, "startAndFail",
            MethodType.methodType(MemorySegment.class, MemorySegment.class, long.class, MemorySegment.class)).bindTo(this));

        assertThrows(RuntimeException.class, () -> FoliaTasks.submit(plugin, TaskRequest.newBuilder().setKind(TaskKind.ASYNC), task -> {
            running.set(task);
            entered.countDown();
            try {
                if (!finish.await(5, TimeUnit.SECONDS)) callbackFailure.set(new AssertionError("Callback was not released"));
            } catch (InterruptedException interrupted) {
                Thread.currentThread().interrupt();
                callbackFailure.set(interrupted);
            }
        }, null, 0, 1));
        assertEquals(ScheduledTask.ExecutionState.CANCELLED_RUNNING, running.get().getExecutionState());
        finish.countDown();
        worker.join(Duration.ofSeconds(5));
        assertFalse(worker.isAlive());
        assertNull(callbackFailure.get());
        assertEquals(ScheduledTask.ExecutionState.CANCELLED, running.get().getExecutionState());
    }

    private MemorySegment startAndFail(MemorySegment input, long length, MemorySegment outputLength) throws Exception {
        var key = TaskRequest.parseFrom(input.asSlice(0, length).toArray(ValueLayout.JAVA_BYTE)).getKey();
        worker = Thread.ofPlatform().daemon().start(() -> FoliaTasks.dispatch(key.getHandler(), key.getGeneration(), false));
        if (!entered.await(5, TimeUnit.SECONDS)) throw new IllegalStateException("Callback did not start");
        throw new IllegalStateException("Schedule response failed after acceptance");
    }

    private static Field nativeHandle(String name) throws Exception {
        Field field = NativeBridgeFfi.class.getDeclaredField(name);
        field.setAccessible(true);
        return field;
    }
}
