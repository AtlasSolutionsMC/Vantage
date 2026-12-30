package org.patchbukkit.bootstrap;

import net.bytebuddy.ByteBuddy;
import net.bytebuddy.agent.ByteBuddyAgent;
import net.bytebuddy.dynamic.loading.ClassReloadingStrategy;
import net.bytebuddy.implementation.MethodCall;
import net.bytebuddy.matcher.ElementMatchers;
import patchbukkit.bridge.NativeBridgeFfi;
import patchbukkit.config.GetPatchBukkitConfigResponse;

/** Java-only tests run in separate JVMs without the native configuration provider. */
public final class TestPluginConfiguration {
    private TestPluginConfiguration() {}

    public static void install() throws NoSuchMethodException {
        ByteBuddyAgent.install();
        new ByteBuddy().redefine(NativeBridgeFfi.class)
            .method(ElementMatchers.named("getPatchBukkitConfig"))
            .intercept(MethodCall.invoke(TestPluginConfiguration.class.getMethod("config")))
            .make().load(NativeBridgeFfi.class.getClassLoader(), ClassReloadingStrategy.fromInstalledAgent());
    }

    public static GetPatchBukkitConfigResponse config() {
        return GetPatchBukkitConfigResponse.getDefaultInstance();
    }
}
