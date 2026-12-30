package org.patchbukkit.bootstrap;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.jar.JarEntry;
import java.util.jar.JarOutputStream;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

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

    private static boolean skip(Path path, String... disabled) {
        return PluginCompatibilityFilter.inspect(path, java.util.List.of(disabled)) == null;
    }

    @Test
    void acceptsTopLevelBooleanInAuthoritativeDescriptor() throws Exception {
        String supported = DESCRIPTOR + "folia-supported: true\n";
        assertFalse(skip(jar("plugin.yml", supported)));
        assertFalse(skip(jar("paper-plugin.yml", supported)));
        assertFalse(skip(jar("paper-plugin.yml", supported, "plugin.yml", supported)));
    }

    @Test
    void rejectsNestedTextStringsAndFalseValues() throws Exception {
        String[] declarations = {
            "",
            "folia-supported: false\n",
            "folia-supported: 'true'\n",
            "folia-supported: yes\n",
            "folia-supported: on\n",
            "extra: 1\nextra: 2\nfolia-supported: true\n",
            "defaults: &base {folia-supported: true}\n<<: *base\n",
            "custom:\n  folia-supported: true\n",
            "description: |\n  folia-supported: true\n",
            "description: 'folia-supported: true'\n",
            "# folia-supported: true\n",
            "folia-supported: false\nfolia-supported: true\n",
            "folia-supported: [true\n"
        };
        for (String declaration : declarations) {
            for (String name : java.util.List.of("plugin.yml", "paper-plugin.yml")) {
                assertTrue(skip(jar(name, DESCRIPTOR + declaration)), name + ": " + declaration);
            }
        }
    }

    @Test
    void rejectsContradictoryDescriptorsAndUsesPaperPrecedence() throws Exception {
        String supported = DESCRIPTOR + "folia-supported: true\n";
        String unsupported = DESCRIPTOR + "folia-supported: false\n";
        assertTrue(skip(jar("paper-plugin.yml", supported, "plugin.yml", unsupported)));
        assertTrue(skip(jar("paper-plugin.yml", unsupported, "plugin.yml", supported)));
        assertTrue(skip(jar("paper-plugin.yml", DESCRIPTOR, "plugin.yml", supported)));
        assertFalse(skip(jar("paper-plugin.yml", supported, "plugin.yml", DESCRIPTOR)));
    }

    @Test
    void disabledNamesStillApplyToSupportedPlugins() throws Exception {
        Path path = jar("plugin.yml", DESCRIPTOR + "folia-supported: true\n");
        assertTrue(skip(path, "fIxTuRe"));
        assertFalse(skip(path, "Other"));
    }

    @Test
    void failsClosedWhenConfigurationOrInspectionFails() throws Exception {
        Path supported = jar("plugin.yml", DESCRIPTOR + "folia-supported: true\n");
        assertNull(PluginCompatibilityFilter.inspect(supported, null));
        assertTrue(skip(null));
        assertTrue(skip(directory.resolve("missing.jar")));
        Path invalid = directory.resolve("invalid.jar");
        Files.writeString(invalid, "not a jar");
        assertTrue(skip(invalid));
        assertTrue(skip(jar("other.yml", DESCRIPTOR)));
        assertTrue(skip(jar("plugin.yml", "name: [broken")));
    }
}
