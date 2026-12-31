package org.patchbukkit.bootstrap;

import static org.junit.jupiter.api.Assertions.*;

import io.papermc.paper.plugin.entrypoint.Entrypoint;
import io.papermc.paper.plugin.entrypoint.EntrypointHandler;
import io.papermc.paper.plugin.loader.PluginLoader;
import io.papermc.paper.plugin.provider.PluginProvider;
import io.papermc.paper.plugin.provider.source.DirectoryProviderSource;
import io.papermc.paper.plugin.provider.source.FileProviderSource;
import io.papermc.paper.plugin.provider.type.PluginFileType;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.List;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;
import java.util.jar.JarOutputStream;
import net.bytebuddy.ByteBuddy;
import net.bytebuddy.implementation.MethodCall;
import net.bytebuddy.implementation.StubMethod;
import net.bytebuddy.matcher.ElementMatchers;
import org.bukkit.plugin.InvalidPluginException;
import org.bukkit.plugin.java.JavaPlugin;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

public class PluginAdmissionTest {
    private static final List<String> INITIALIZED = new ArrayList<>();
    private static final String SUPPORTED = "folia-supported: true\n";

    @TempDir
    Path directory;

    @BeforeAll
    static void installPolicy() throws Exception {
        TestPluginConfiguration.install(false);
        EventBridge.patch();
        PluginCompatibilityFilter.patch();
        BridgePatcher.applyAll();
        PluginCompatibilityFilter.initialize();
    }

    @BeforeEach
    void initializePluginDirectory() throws Exception {
        INITIALIZED.clear();
        io.papermc.paper.plugin.PluginInitializerManager.init(HeadlessPaperServer.createOptions(directory));
    }

    public static void initialized(String name) {
        INITIALIZED.add(name);
    }

    private static String descriptor(String name, String extra) {
        return "name: " + name + "\nversion: '1.0'\nmain: admission." + name
            + "\napi-version: '1.21'\n" + extra;
    }

    private Path jar(String name, String descriptorName, String extra, boolean loader) throws Exception {
        Path path = directory.resolve(name + ".jar");
        try (var output = new JarOutputStream(Files.newOutputStream(path))) {
            entry(output, descriptorName, descriptor(name, extra).getBytes(StandardCharsets.UTF_8));
            String main = "admission." + name;
            entry(output, main.replace('.', '/') + ".class", new ByteBuddy().subclass(JavaPlugin.class).name(main)
                .invokable(ElementMatchers.isTypeInitializer())
                .intercept(MethodCall.invoke(PluginAdmissionTest.class.getMethod("initialized", String.class)).with(main))
                .make().getBytes());
            if (loader) {
                String loaderName = main + "Loader";
                entry(output, loaderName.replace('.', '/') + ".class", new ByteBuddy().subclass(Object.class)
                    .implement(PluginLoader.class).name(loaderName)
                    .invokable(ElementMatchers.isTypeInitializer())
                    .intercept(MethodCall.invoke(PluginAdmissionTest.class.getMethod("initialized", String.class)).with(loaderName))
                    .method(ElementMatchers.named("classloader")).intercept(StubMethod.INSTANCE).make().getBytes());
            }
        }
        return path;
    }

    private static void entry(JarOutputStream output, String name, byte[] bytes) throws Exception {
        output.putNextEntry(new JarEntry(name));
        output.write(bytes);
        output.closeEntry();
    }

    private static class Providers implements EntrypointHandler, AutoCloseable {
        final List<PluginProvider<?>> plugins = new ArrayList<>();

        @Override
        public <T> void register(Entrypoint<T> entrypoint, PluginProvider<T> provider) {
            plugins.add(provider);
        }

        @Override
        public void enter(Entrypoint<?> entrypoint) {}

        @Override
        public void close() throws Exception {
            for (PluginProvider<?> plugin : plugins) plugin.file().close();
        }
    }

    @Test
    void requiredNonClasspathDependencyIsRejectedBeforeCustomLoaderButOptionalStillWorks() throws Exception {
        Path rejected = jar("Rejected", "plugin.yml", "folia-supported: false\n", false);
        String dependency = "dependencies:\n  server:\n    Rejected:\n      join-classpath: false\n      required: ";
        Path required = jar("Required", "paper-plugin.yml", SUPPORTED + "loader: admission.RequiredLoader\n"
            + dependency + "true\n", true);
        Path optional = jar("Optional", "paper-plugin.yml", SUPPORTED + "loader: admission.OptionalLoader\n"
            + dependency + "false\n", true);
        try (var providers = new Providers()) {
            DirectoryProviderSource.INSTANCE.registerProviders(providers, List.of(required, rejected, optional));
            assertTrue(INITIALIZED.contains("admission.OptionalLoader"), INITIALIZED::toString);
            assertFalse(INITIALIZED.contains("admission.RequiredLoader"), INITIALIZED::toString);
            assertFalse(INITIALIZED.contains("admission.Rejected"), INITIALIZED::toString);
            assertEquals(List.of("Optional"), providers.plugins.stream().map(p -> p.getMeta().getName()).toList());
        }
    }

    @Test
    void dependencyReplacementIsRecheckedBeforeInstanceCreation() throws Exception {
        Path dependency = jar("Dependency", "plugin.yml", SUPPORTED, false);
        Path replacement = jar("Replacement", "plugin.yml", "folia-supported: false\n", false);
        Path dependent = jar("Dependent", "paper-plugin.yml", SUPPORTED + "loader: admission.DependentLoader\n"
            + "dependencies:\n  server:\n    Dependency:\n      required: true\n", true);
        try (var providers = new Providers()) {
            DirectoryProviderSource.INSTANCE.registerProviders(providers, List.of(dependency, dependent));
            PluginProvider<?> provider = providers.plugins.stream().filter(p -> p.getMeta().getName().equals("Dependent"))
                .findFirst().orElseThrow();
            // Windows locks open JARs. Only the dependent's handle is needed for the check below.
            providers.plugins.stream().filter(p -> p.getMeta().getName().equals("Dependency"))
                .findFirst().orElseThrow().file().close();
            Files.copy(replacement, dependency, StandardCopyOption.REPLACE_EXISTING);
            assertAll(
                () -> assertThrows(InvalidPluginException.class, provider::createInstance),
                () -> assertFalse(INITIALIZED.contains("admission.Dependent"), INITIALIZED::toString));
        }
    }

    @Test
    void dependencyReplacementIsRecheckedBeforeCustomLoader() throws Exception {
        // Discovery can precede a later source registration, without executing any factory yet.
        Path dependency = jar("Dependency", "plugin.yml", SUPPORTED, false);
        Path replacement = jar("Replacement", "plugin.yml", "folia-supported: false\n", false);
        Path dependent = jar("Dependent", "paper-plugin.yml", SUPPORTED + "loader: admission.DependentLoader\n"
            + "dependencies:\n  server:\n    Dependency:\n      required: true\n", true);
        try (var providers = new Providers()) {
            PluginCompatibilityFilter.Batch previous = PluginCompatibilityFilter.currentBatch();
            try {
                PluginCompatibilityFilter.beginBatch(providers, List.of(dependency, dependent));
                Files.copy(replacement, dependency, StandardCopyOption.REPLACE_EXISTING);
                assertAll(
                    () -> assertThrows(InvalidPluginException.class, () ->
                        new FileProviderSource(Path::toString).registerProviders(providers, dependent)),
                    () -> assertFalse(INITIALIZED.contains("admission.DependentLoader"), INITIALIZED::toString));
                assertTrue(providers.plugins.isEmpty());
            } finally {
                PluginCompatibilityFilter.restoreBatch(previous);
            }
        }
    }

    @Test
    void registrationCannotChooseAnUnapprovedSecondaryDescriptor() throws Exception {
        Path path = jar("Primary", "paper-plugin.yml", SUPPORTED, true);
        // Rebuild the fixture with both descriptors without changing the generated classes.
        Path dual = directory.resolve("dual.jar");
        try (var source = new JarFile(path.toFile()); var output = new JarOutputStream(Files.newOutputStream(dual))) {
            for (var entries = source.entries(); entries.hasMoreElements();) {
                var item = entries.nextElement();
                try (var input = source.getInputStream(item)) {
                    entry(output, item.getName(), input.readAllBytes());
                }
            }
            entry(output, "plugin.yml", descriptor("Primary", "paper-plugin-loader: admission.PrimaryLoader\n")
                .getBytes(StandardCharsets.UTF_8));
        }
        assertFalse(HeadlessPaperServer.shouldSkipPluginJar(dual));
        try (var providers = new Providers(); var file = new JarFile(dual.toFile())) {
            assertAll(
                () -> assertThrows(InvalidPluginException.class, () -> PluginFileType.SPIGOT.register(providers, file, dual)),
                () -> assertFalse(INITIALIZED.contains("admission.PrimaryLoader"), INITIALIZED::toString));
            assertTrue(providers.plugins.isEmpty());
        }
    }
}
