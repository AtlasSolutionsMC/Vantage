package org.patchbukkit.bootstrap;

import io.papermc.paper.plugin.provider.type.PluginFileType;
import java.io.InputStream;
import java.nio.file.Path;
import java.util.Map;
import java.util.function.Supplier;
import java.util.jar.JarFile;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.yaml.snakeyaml.LoaderOptions;
import org.yaml.snakeyaml.Yaml;
import org.yaml.snakeyaml.constructor.SafeConstructor;
import org.bukkit.plugin.Plugin;
import patchbukkit.config.GetPatchBukkitConfigResponse;

/** Checks a plugin before Paper registers its provider. */
final class PluginCompatibilityFilter {

    private static final Logger LOGGER = Logger.getLogger("PatchBukkit");

    private PluginCompatibilityFilter() {}

    static boolean shouldSkip(Path path, Supplier<GetPatchBukkitConfigResponse> configSource) {
        if (path == null) return true;
        try {
            GetPatchBukkitConfigResponse config = configSource.get();
            if (config == null) {
                LOGGER.warning("[PatchBukkit] Skipping plugin because configuration is unavailable: " + path);
                return true;
            }

            try (JarFile jar = new JarFile(path.toFile(), true, JarFile.OPEN_READ, JarFile.runtimeVersion())) {
                PluginFileType<?, ?> type = PluginFileType.guessType(jar);
                if (type == null) {
                    LOGGER.warning("[PatchBukkit] Skipping plugin without a descriptor: " + path);
                    return true;
                }

                // Ask Paper to parse the descriptor it will actually use.
                String name = type.getConfig(jar).getName();
                if (name == null || name.isBlank()) {
                    LOGGER.warning("[PatchBukkit] Skipping plugin without a name: " + path);
                    return true;
                }
                if (config.getDisabledPluginsList().stream().anyMatch(name::equalsIgnoreCase)) {
                    LOGGER.info("[PatchBukkit] Skipping disabled plugin '" + name + "' (" + path.getFileName() + ")");
                    return true;
                }

                // Explicitly disabling the Folia requirement still respects the disabled list.
                if (!config.getRequireFoliaSupport()) return false;

                String authoritative = type == PluginFileType.PAPER ? "paper-plugin.yml" : "plugin.yml";
                String secondary = type == PluginFileType.PAPER ? "plugin.yml" : "paper-plugin.yml";
                if (!declaresFoliaSupport(jar, authoritative)
                    || (jar.getJarEntry(secondary) != null && contradictsFoliaSupport(jar, secondary))) {
                    LOGGER.info("[PatchBukkit] Skipping plugin '" + name + "' (" + path.getFileName()
                        + ") because its descriptor does not consistently declare folia-supported: true");
                    return true;
                }
                return false;
            }
        } catch (Throwable t) {
            LOGGER.log(Level.WARNING, "[PatchBukkit] Skipping plugin after configuration or inspection failed: " + path, t);
            return true;
        }
    }

    private static Map<?, ?> readDescriptor(JarFile jar, String name) throws Exception {
        var entries = jar.stream().filter(entry -> entry.getName().equals(name)).count();
        if (entries != 1) throw new IllegalArgumentException("Missing or duplicate descriptor: " + name);
        var entry = jar.getJarEntry(name);
        if (entry == null || entry.isDirectory()) throw new IllegalArgumentException("Invalid descriptor: " + name);
        LoaderOptions options = new LoaderOptions();
        options.setAllowDuplicateKeys(false);
        try (InputStream input = jar.getInputStream(entry)) {
            Object document = new Yaml(new SafeConstructor(options)).load(input);
            if (!(document instanceof Map<?, ?> mapping)) {
                throw new IllegalArgumentException("Descriptor must be a mapping: " + name);
            }
            return mapping;
        }
    }

    private static boolean declaresFoliaSupport(JarFile jar, String name) throws Exception {
        return Boolean.TRUE.equals(readDescriptor(jar, name).get("folia-supported"));
    }

    static boolean declaresFoliaSupport(Plugin plugin) {
        try {
            var source = plugin.getClass().getProtectionDomain().getCodeSource();
            if (source == null || !source.getLocation().getProtocol().equals("file")) return false;
            try (JarFile jar = new JarFile(Path.of(source.getLocation().toURI()).toFile())) {
                var type = PluginFileType.guessType(jar);
                if (type == null || !plugin.getName().equalsIgnoreCase(type.getConfig(jar).getName())) return false;
                String authoritative = type == PluginFileType.PAPER ? "paper-plugin.yml" : "plugin.yml";
                String secondary = type == PluginFileType.PAPER ? "plugin.yml" : "paper-plugin.yml";
                return declaresFoliaSupport(jar, authoritative)
                    && (jar.getJarEntry(secondary) == null || !contradictsFoliaSupport(jar, secondary));
            }
        } catch (Exception | LinkageError e) {
            LOGGER.log(Level.FINE, "Could not verify Folia support for " + plugin.getName(), e);
            return false;
        }
    }

    private static boolean contradictsFoliaSupport(JarFile jar, String name) throws Exception {
        Map<?, ?> descriptor = readDescriptor(jar, name);
        return descriptor.containsKey("folia-supported") && !Boolean.TRUE.equals(descriptor.get("folia-supported"));
    }
}
