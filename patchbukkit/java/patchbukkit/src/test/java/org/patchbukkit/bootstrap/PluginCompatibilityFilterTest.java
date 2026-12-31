package org.patchbukkit.bootstrap;

import static org.junit.jupiter.api.Assertions.*;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.jar.JarEntry;
import java.util.jar.JarOutputStream;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import patchbukkit.config.GetPatchBukkitConfigResponse;

class PluginCompatibilityFilterTest {
    private static final String HEADER = "name: Fixture\nversion: '1'\nmain: fixture.Main\napi-version: '1.21'\n";
    private static final String YES = "folia-supported: true\n";
    private static final String NO = "folia-supported: false\n";
    private static final GetPatchBukkitConfigResponse STRICT = GetPatchBukkitConfigResponse.newBuilder()
        .setRequireFoliaSupport(true).build();
    @TempDir Path directory;

    private Path fixture(String... files) throws IOException {
        Path jar = Files.createTempFile(directory, "plugin-", ".jar");
        try (var out = new JarOutputStream(Files.newOutputStream(jar))) {
            for (int i = 0; i < files.length; i += 2) {
                out.putNextEntry(new JarEntry(files[i]));
                out.write((HEADER + files[i + 1]).getBytes(StandardCharsets.UTF_8));
                out.closeEntry();
            }
        }
        return jar;
    }

    @Test void requiresTopLevelBooleanInSelectedDescriptor() throws IOException {
        for (var file : new String[]{"plugin.yml", "paper-plugin.yml"}) {
            assertFalse(PluginCompatibilityFilter.shouldSkip(fixture(file, YES), () -> STRICT));
            for (var declaration : new String[]{"", NO, "folia-supported: 'true'", "custom:\n  " + YES,
                    "description: |\n  " + YES, NO + YES, "folia-supported: [true"}) {
                assertTrue(PluginCompatibilityFilter.shouldSkip(fixture(file, declaration), () -> STRICT), declaration);
            }
        }
    }

    @Test void secondaryDescriptorCannotOverridePaper() throws IOException {
        assertTrue(PluginCompatibilityFilter.shouldSkip(fixture("paper-plugin.yml", "", "plugin.yml", YES), () -> STRICT));
        assertTrue(PluginCompatibilityFilter.shouldSkip(fixture("paper-plugin.yml", YES, "plugin.yml", NO), () -> STRICT));
        assertFalse(PluginCompatibilityFilter.shouldSkip(fixture("paper-plugin.yml", YES, "plugin.yml", ""), () -> STRICT));
    }

    @Test void disabledPluginsAreSkippedEvenWhenFoliaIsOptional() throws IOException {
        var jar = fixture("plugin.yml", "");
        assertFalse(PluginCompatibilityFilter.shouldSkip(jar, GetPatchBukkitConfigResponse::getDefaultInstance));
        assertTrue(PluginCompatibilityFilter.shouldSkip(jar, () -> GetPatchBukkitConfigResponse.newBuilder()
            .addDisabledPlugins("fIxTuRe").build()));
    }

    @Test void unreadableConfigurationAndDescriptorsDoNotAdmitPlugins() throws IOException {
        var jar = fixture("plugin.yml", YES);
        assertTrue(PluginCompatibilityFilter.shouldSkip(jar, () -> null));
        assertTrue(PluginCompatibilityFilter.shouldSkip(jar, () -> { throw new IllegalStateException(); }));
        assertTrue(PluginCompatibilityFilter.shouldSkip(fixture(), () -> STRICT));
        assertTrue(PluginCompatibilityFilter.shouldSkip(directory.resolve("missing.jar"), () -> STRICT));
    }
}
