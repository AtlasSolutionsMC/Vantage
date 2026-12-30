package org.patchbukkit.bootstrap;

import io.papermc.paper.plugin.provider.type.PluginFileType;
import java.io.IOException;
import java.nio.file.Path;
import java.util.Map;
import java.util.function.Supplier;
import java.util.jar.JarFile;
import java.util.logging.Logger;
import org.yaml.snakeyaml.LoaderOptions;
import org.yaml.snakeyaml.Yaml;
import org.yaml.snakeyaml.constructor.SafeConstructor;
import patchbukkit.config.GetPatchBukkitConfigResponse;

final class PluginCompatibilityFilter {
    private static final Logger LOGGER = Logger.getLogger("PatchBukkit");
    private static final String FOLIA = "folia-supported";
    private static final String PAPER = "paper-plugin.yml";
    private static final String BUKKIT = "plugin.yml";

    private PluginCompatibilityFilter() {}

    static boolean shouldSkip(Path path, Supplier<GetPatchBukkitConfigResponse> configSource) {
        if (path == null) return true;
        try (var jar = new JarFile(path.toFile(), true, JarFile.OPEN_READ, JarFile.runtimeVersion())) {
            var config = configSource.get();
            if (config == null) {
                LOGGER.warning("[PatchBukkit] Skipping " + path.getFileName() + ": plugin configuration unavailable");
                return true;
            }
            var type = PluginFileType.guessType(jar);
            if (type == null) throw new IOException("Missing plugin descriptor");
            String name = type.getConfig(jar).getName();
            if (name == null || name.isBlank()) throw new IOException("Missing plugin name");
            if (config.getDisabledPluginsList().stream().anyMatch(name::equalsIgnoreCase)) {
                LOGGER.info("[PatchBukkit] Skipping disabled plugin '" + name + "'");
                return true;
            }
            if (!config.getRequireFoliaSupport()) return false;
            if (declaresFoliaSupport(jar, type == PluginFileType.PAPER)) return false;
            LOGGER.info("[PatchBukkit] Skipping plugin '" + name + "': missing or conflicting folia-supported: true");
            return true;
        } catch (Exception | LinkageError error) {
            LOGGER.warning("[PatchBukkit] Skipping " + path.getFileName() + ": " + error.getMessage());
            return true;
        }
    }

    static boolean declaresFoliaSupport(org.bukkit.plugin.Plugin plugin) {
        try {
            var source = plugin.getClass().getProtectionDomain().getCodeSource();
            if (source == null || !source.getLocation().getProtocol().equals("file")) return false;
            try (var jar = new JarFile(Path.of(source.getLocation().toURI()).toFile())) {
                var type = PluginFileType.guessType(jar);
                return type != null && plugin.getName().equalsIgnoreCase(type.getConfig(jar).getName())
                    && declaresFoliaSupport(jar, type == PluginFileType.PAPER);
            }
        } catch (Exception | LinkageError error) {
            LOGGER.warning("Could not verify Folia support for " + plugin.getName() + ": " + error.getMessage());
            return false;
        }
    }

    private static boolean declaresFoliaSupport(JarFile jar, boolean paper) throws IOException {
        String primary = paper ? PAPER : BUKKIT;
        String secondary = paper ? BUKKIT : PAPER;
        if (!Boolean.TRUE.equals(descriptor(jar, primary).get(FOLIA))) return false;
        if (jar.getJarEntry(secondary) == null) return true;
        var other = descriptor(jar, secondary);
        return !other.containsKey(FOLIA) || Boolean.TRUE.equals(other.get(FOLIA));
    }

    private static Map<?, ?> descriptor(JarFile jar, String name) throws IOException {
        var entry = jar.getJarEntry(name);
        if (entry == null || entry.isDirectory()
            || jar.stream().filter(candidate -> candidate.getName().equals(name)).limit(2).count() != 1) {
            throw new IOException("Missing or duplicate " + name);
        }
        var options = new LoaderOptions();
        options.setAllowDuplicateKeys(false);
        try (var input = jar.getInputStream(entry)) {
            Object document = new Yaml(new SafeConstructor(options)).load(input);
            if (document instanceof Map<?, ?> mapping) return mapping;
            throw new IOException("Invalid " + name);
        }
    }
}
