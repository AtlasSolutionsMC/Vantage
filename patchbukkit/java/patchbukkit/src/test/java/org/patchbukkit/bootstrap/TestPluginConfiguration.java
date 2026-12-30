package org.patchbukkit.bootstrap;

import net.bytebuddy.ByteBuddy;
import net.bytebuddy.agent.ByteBuddyAgent;
import net.bytebuddy.dynamic.loading.ClassReloadingStrategy;
import net.bytebuddy.implementation.MethodCall;
import net.bytebuddy.matcher.ElementMatchers;
import patchbukkit.bridge.NativeBridgeFfi;
import patchbukkit.config.GetPatchBukkitConfigResponse;

/** Supplies the native configuration for headless server tests without a Rust host. */
public final class TestPluginConfiguration {

    private static GetPatchBukkitConfigResponse config;

    private TestPluginConfiguration() {}

    public static GetPatchBukkitConfigResponse getConfig() {
        return config;
    }

    public static void install(boolean requireFolia) throws Exception {
        config = GetPatchBukkitConfigResponse.newBuilder().setRequireFoliaSupport(requireFolia).build();
        ByteBuddyAgent.install();
        new ByteBuddy()
            .redefine(NativeBridgeFfi.class)
            .method(ElementMatchers.named("getPatchBukkitConfig"))
            .intercept(MethodCall.invoke(TestPluginConfiguration.class.getMethod("getConfig")))
            .make()
            .load(NativeBridgeFfi.class.getClassLoader(), ClassReloadingStrategy.fromInstalledAgent());
    }
}
