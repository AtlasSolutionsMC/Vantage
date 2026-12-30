package org.patchbukkit.bootstrap;

import io.papermc.paper.plugin.configuration.PluginMeta;
import io.papermc.paper.plugin.provider.PluginProvider;
import io.papermc.paper.plugin.provider.configuration.PaperPluginMeta;
import io.papermc.paper.plugin.provider.source.DirectoryProviderSource;
import io.papermc.paper.plugin.provider.source.FileProviderSource;
import io.papermc.paper.plugin.provider.type.PluginFileType;
import io.papermc.paper.plugin.provider.type.paper.PaperPluginParent;
import io.papermc.paper.plugin.provider.type.spigot.SpigotPluginProvider;
import java.io.File;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.jar.JarFile;
import java.util.logging.Logger;
import net.bytebuddy.asm.Advice;
import net.bytebuddy.matcher.ElementMatchers;
import org.bukkit.Bukkit;
import org.bukkit.plugin.InvalidPluginException;
import org.bukkit.plugin.java.JavaPluginLoader;
import org.yaml.snakeyaml.LoaderOptions;
import org.yaml.snakeyaml.Yaml;
import org.yaml.snakeyaml.constructor.SafeConstructor;
import org.yaml.snakeyaml.nodes.MappingNode;
import org.yaml.snakeyaml.nodes.ScalarNode;
import org.yaml.snakeyaml.nodes.Tag;
import patchbukkit.bridge.NativeBridgeFfi;
import patchbukkit.common.EmptyRequest;

/** Admission must precede the provider factory: it can execute a plugin's custom loader. */
public final class PluginCompatibilityFilter {
    private static final Logger LOGGER = Logger.getLogger("PatchBukkit");
    private static final int MAX_DESCRIPTOR_BYTES = 1024 * 1024;
    private static final String SOURCE = "PluginCompatibilityFilter";
    private static final List<Class<?>> PROVIDERS = List.of(SpigotPluginProvider.class,
        PaperPluginParent.PaperBootstrapProvider.class, PaperPluginParent.PaperServerPluginProvider.class);
    private static volatile List<String> disabled;

    private PluginCompatibilityFilter() {}

    static void patch() {
        BridgePatcher.register(DirectoryProviderSource.class, SOURCE, builder -> builder.visit(
            Advice.to(DirectoryAdvice.class).on(ElementMatchers.named("registerProviders")
                .and(ElementMatchers.takesArgument(1, List.class)))));
        BridgePatcher.register(PluginFileType.class, SOURCE, builder -> builder.visit(
            Advice.to(RegistrationAdvice.class).on(ElementMatchers.named("register")
                .and(ElementMatchers.takesArgument(1, JarFile.class)))));
        BridgePatcher.register(JavaPluginLoader.class, SOURCE, builder -> builder.visit(
            Advice.to(LegacyAdvice.class).on(ElementMatchers.named("loadPlugin")
                .and(ElementMatchers.takesArguments(File.class)))));
        for (Class<?> provider : PROVIDERS) {
            BridgePatcher.register(provider, SOURCE, builder -> builder.visit(Advice.to(InstanceAdvice.class)
                .on(ElementMatchers.named("createInstance").and(ElementMatchers.not(ElementMatchers.isBridge())))));
        }
    }

    static void initialize() {
        disabled = null;
        for (Class<?> type : List.of(DirectoryProviderSource.class, PluginFileType.class, JavaPluginLoader.class)) {
            requirePatch(type, SOURCE);
        }
        for (Class<?> provider : PROVIDERS) requirePatch(provider, SOURCE);
        requirePatch(FileProviderSource.class, "EventBridge");
        var config = NativeBridgeFfi.getPatchBukkitConfig(EmptyRequest.getDefaultInstance());
        if (config == null) throw new IllegalStateException("Java plugin policy unavailable");
        if (!config.getRequireFoliaSupport()) LOGGER.warning("Ignoring legacy require-folia-support = false");
        disabled = List.copyOf(config.getDisabledPluginsList());
    }

    static void requirePatch(Class<?> type, String source) {
        if (!BridgePatcher.getAppliedSources(type).contains(source)) {
            throw new IllegalStateException("Missing mandatory " + source + " hook on " + type.getName());
        }
    }

    static boolean shouldSkip(Path path) {
        return inspect(path, disabled) == null;
    }

    static PluginMeta inspect(Path path, List<String> disabledNames) {
        if (path == null || disabledNames == null) return null;
        try (JarFile jar = new JarFile(path.toFile(), true, JarFile.OPEN_READ, JarFile.runtimeVersion())) {
            return inspect(jar, disabledNames);
        } catch (Exception | LinkageError e) {
            LOGGER.warning("Skipping " + path.getFileName() + ": " + e.getMessage());
            return null;
        }
    }

    private static PluginMeta inspect(JarFile jar, List<String> disabledNames) throws Exception {
        PluginFileType<?, ?> type = PluginFileType.guessType(jar);
        if (type == null) throw new InvalidPluginException("Missing plugin descriptor");
        String primary = type == PluginFileType.PAPER ? PluginFileType.PAPER_PLUGIN_YML : "plugin.yml";
        if (!Boolean.TRUE.equals(declaration(jar, primary))) {
            throw new InvalidPluginException(primary + " must declare folia-supported: true");
        }
        if (type == PluginFileType.PAPER && jar.getJarEntry("plugin.yml") != null
            && Boolean.FALSE.equals(declaration(jar, "plugin.yml"))) {
            throw new InvalidPluginException("Conflicting Folia declarations");
        }
        PluginMeta meta = type.getConfig(jar);
        if (meta.getName() == null || meta.getName().isBlank()) throw new InvalidPluginException("Missing plugin name");
        if (disabledNames.stream().anyMatch(meta.getName()::equalsIgnoreCase)) {
            throw new InvalidPluginException("Disabled plugin " + meta.getName());
        }
        return meta;
    }

    private static Boolean declaration(JarFile jar, String name) throws IOException {
        var entry = jar.getJarEntry(name);
        if (entry == null || entry.isDirectory() || !name.equals(entry.getRealName())
            || entry.getSize() < 0 || entry.getSize() > MAX_DESCRIPTOR_BYTES
            || jar.stream().filter(e -> name.equals(e.getName())).limit(2).count() != 1) {
            throw new IOException("Invalid or duplicate " + name);
        }
        LoaderOptions options = new LoaderOptions();
        options.setAllowDuplicateKeys(false);
        options.setCodePointLimit(MAX_DESCRIPTOR_BYTES);
        class Descriptor extends SafeConstructor {
            Descriptor() {
                super(options);
                setAllowDuplicateKeys(false);
            }
            void validate(MappingNode mapping) { constructDocument(mapping); }
        }
        Descriptor parser = new Descriptor();
        try (var input = new InputStreamReader(jar.getInputStream(entry), StandardCharsets.UTF_8.newDecoder())) {
            if (!(new Yaml(options).compose(input) instanceof MappingNode mapping) || mapping.isMerged()) {
                throw new IOException("Expected a descriptor mapping in " + name);
            }
            // Inspect the actual top-level scalar. YAML 1.1 also coerces yes/on into Boolean.TRUE.
            Boolean declared = null;
            for (var pair : mapping.getValue()) {
                if (pair.getKeyNode() instanceof ScalarNode key && key.getValue().equals("folia-supported")) {
                    if (declared != null) throw new IOException("Duplicate folia-supported in " + name);
                    declared = pair.getValueNode() instanceof ScalarNode value && Tag.BOOL.equals(value.getTag())
                        && value.isPlain() && "true".equalsIgnoreCase(value.getValue());
                }
            }
            parser.validate(mapping);
            return declared;
        }
    }

    public static List<Path> admitted(List<Path> paths) {
        Map<Path, PluginMeta> candidates = new LinkedHashMap<>();
        for (Path path : paths) {
            PluginMeta meta = inspect(path, disabled);
            if (meta != null) candidates.put(path, meta);
        }
        // Paper may run loaders before resolving the dependency graph. Prune hard dependencies first.
        Set<String> available = new HashSet<>();
        do {
            available.clear();
            for (PluginMeta meta : candidates.values()) {
                available.add(meta.getName().toLowerCase(Locale.ROOT));
                for (String alias : meta.getProvidedPlugins()) available.add(alias.toLowerCase(Locale.ROOT));
            }
        } while (candidates.values().removeIf(meta -> !dependenciesAvailable(meta, available)));
        return List.copyOf(candidates.keySet());
    }

    private static boolean dependenciesAvailable(PluginMeta meta, Set<String> available) {
        Set<String> required = new HashSet<>(meta.getPluginDependencies());
        if (meta instanceof PaperPluginMeta paper) {
            paper.getBootstrapDependencies().forEach((name, dep) -> { if (dep.required()) required.add(name); });
        }
        for (String name : required) {
            if (!available.contains(name.toLowerCase(Locale.ROOT)) && (Bukkit.getServer() == null
                || Bukkit.getPluginManager().getPlugin(name) == null)) {
                LOGGER.warning("Skipping " + meta.getName() + ": missing required plugin " + name);
                return false;
            }
        }
        return true;
    }

    public static void verify(JarFile jar, Path path, String expectedName) throws Exception {
        PluginMeta meta = inspect(jar, disabled);
        PluginMeta current = inspect(path, disabled);
        if (current == null || !meta.getName().equals(current.getName())
            || !meta.getMainClass().equals(current.getMainClass()) || meta.getClass() != current.getClass()
            || (expectedName != null && !expectedName.equals(meta.getName()))) {
            throw new InvalidPluginException("Plugin changed during discovery: " + path);
        }
    }

    public static class DirectoryAdvice {
        @Advice.OnMethodEnter
        public static void enter(@Advice.Argument(value = 1, readOnly = false) List<Path> paths) {
            paths = PluginCompatibilityFilter.admitted(paths);
        }
    }

    public static class RegistrationAdvice {
        @Advice.OnMethodEnter
        public static void enter(@Advice.Argument(1) JarFile jar, @Advice.Argument(2) Path path) throws Exception {
            PluginCompatibilityFilter.verify(jar, path, null);
        }
    }

    public static class InstanceAdvice {
        @Advice.OnMethodEnter
        public static void enter(@Advice.This PluginProvider<?> provider) throws Exception {
            PluginCompatibilityFilter.verify(provider.file(), provider.getSource(), provider.getMeta().getName());
        }
    }

    public static void requireSingle(Path path, boolean legacy) throws InvalidPluginException {
        PluginMeta meta = inspect(path, disabled);
        if (meta == null || (legacy && !(meta instanceof org.bukkit.plugin.PluginDescriptionFile))
            || !dependenciesAvailable(meta, Set.of())) {
            throw new InvalidPluginException("Invalid plugin or missing required dependency: " + path);
        }
    }

    public static class LegacyAdvice {
        @Advice.OnMethodEnter
        public static void enter(@Advice.Argument(0) File file) throws InvalidPluginException {
            PluginCompatibilityFilter.requireSingle(file.toPath(), true);
        }
    }
}
