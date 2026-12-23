package org.patchbukkit.bootstrap;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.jar.JarEntry;
import java.util.jar.JarOutputStream;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import patchbukkit.config.GetPatchBukkitConfigResponse;

class PluginCompatibilityFilterTest {

    private static final String DESCRIPTOR = """
        name: Fixture
        version: '1.0'
        main: fixture.Main
        api-version: '1.21'
        """;

    @TempDir
    Path directory;

    private int nextJar;

    private Path jar(String... descriptors) throws Exception {
        Path path = directory.resolve("plugin-" + nextJar++ + ".jar");
        try (var output = new JarOutputStream(Files.newOutputStream(path))) {
            for (int i = 0; i < descriptors.length; i += 2) {
                output.putNextEntry(new JarEntry(descriptors[i]));
                output.write(descriptors[i + 1].getBytes(StandardCharsets.UTF_8));
                output.closeEntry();
            }
        }
        return path;
    }

    private static GetPatchBukkitConfigResponse config(boolean requireFolia, String... disabled) {
        return GetPatchBukkitConfigResponse.newBuilder()
            .setRequireFoliaSupport(requireFolia)
            .addAllDisabledPlugins(java.util.List.of(disabled))
            .build();
    }

    private static boolean skip(Path path, GetPatchBukkitConfigResponse config) {
        return PluginCompatibilityFilter.shouldSkip(path, () -> config);
    }

    @Test
    void acceptsTopLevelBooleanInAuthoritativeDescriptor() throws Exception {
        String supported = DESCRIPTOR + "folia-supported: true\n";
        assertFalse(skip(jar("plugin.yml", supported), config(true)));
        assertFalse(skip(jar("paper-plugin.yml", supported), config(true)));
        assertFalse(skip(jar("paper-plugin.yml", supported, "plugin.yml", supported), config(true)));
    }

    @Test
    void rejectsNestedTextStringsAndFalseValues() throws Exception {
        String[] declarations = {
            "",
            "folia-supported: false\n",
            "folia-supported: 'true'\n",
            "custom:\n  folia-supported: true\n",
            "description: |\n  folia-supported: true\n",
            "description: 'folia-supported: true'\n",
            "# folia-supported: true\n",
            "folia-supported: false\nfolia-supported: true\n",
            "folia-supported: [true\n"
        };
        for (String declaration : declarations) {
            assertTrue(skip(jar("plugin.yml", DESCRIPTOR + declaration), config(true)), declaration);
        }
    }

    @Test
    void rejectsContradictoryDescriptorsAndUsesPaperPrecedence() throws Exception {
        String supported = DESCRIPTOR + "folia-supported: true\n";
        String unsupported = DESCRIPTOR + "folia-supported: false\n";
        assertTrue(skip(jar("paper-plugin.yml", supported, "plugin.yml", unsupported), config(true)));
        assertTrue(skip(jar("paper-plugin.yml", unsupported, "plugin.yml", supported), config(true)));
        assertTrue(skip(jar("paper-plugin.yml", DESCRIPTOR, "plugin.yml", supported), config(true)));
        assertFalse(skip(jar("paper-plugin.yml", supported, "plugin.yml", DESCRIPTOR), config(true)));
    }

    @Test
    void disabledNamesAreCaseInsensitiveEvenWhenFoliaIsOptional() throws Exception {
        Path path = jar("plugin.yml", DESCRIPTOR);
        assertTrue(skip(path, config(true, "fIxTuRe")));
        assertTrue(skip(path, config(false, "fIxTuRe")));
        assertFalse(skip(path, config(false, "Other")));
    }

    @Test
    void failsClosedWhenConfigurationOrInspectionFails() throws Exception {
        Path supported = jar("plugin.yml", DESCRIPTOR + "folia-supported: true\n");
        assertTrue(PluginCompatibilityFilter.shouldSkip(supported, () -> null));
        assertTrue(PluginCompatibilityFilter.shouldSkip(supported, () -> { throw new IllegalStateException("unavailable"); }));
        assertTrue(skip(null, config(false)));
        assertTrue(skip(directory.resolve("missing.jar"), config(false)));
        Path invalid = directory.resolve("invalid.jar");
        Files.writeString(invalid, "not a jar");
        assertTrue(skip(invalid, config(false)));
        assertTrue(skip(jar("other.yml", DESCRIPTOR), config(false)));
        assertTrue(skip(jar("plugin.yml", "name: [broken"), config(false)));
    }
}
