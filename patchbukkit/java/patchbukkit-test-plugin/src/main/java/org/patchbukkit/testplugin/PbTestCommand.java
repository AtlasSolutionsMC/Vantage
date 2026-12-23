package org.patchbukkit.testplugin;

import org.bukkit.Bukkit;
import org.bukkit.plugin.java.JavaPlugin;
import org.bukkit.command.Command;
import org.bukkit.command.CommandExecutor;
import org.bukkit.command.CommandSender;
import org.bukkit.command.TabCompleter;

import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

public final class PbTestCommand implements CommandExecutor, TabCompleter {

    private final JavaPlugin plugin;
    private final TestFramework framework;
    private final File resultsFile;

    public PbTestCommand(JavaPlugin plugin, TestFramework framework, File resultsFile) {
        this.plugin = plugin;
        this.framework = framework;
        this.resultsFile = resultsFile;
    }

    @Override
    public boolean onCommand(CommandSender sender, Command command, String label, String[] args) {
        String target = (args.length > 0) ? args[0].toUpperCase(Locale.ROOT) : "ALL";

        if ("ALL".equals(target)) {
            List<TestResult> results = framework.runAllWithoutScheduler();
            runSchedulerTests(sender, results);
            return true;
        }

        TestCategory category;
        try {
            category = TestCategory.valueOf(target);
        } catch (IllegalArgumentException e) {
            sender.sendMessage("Unknown category: " + target + ". Use /pbtest [category|all]");
            return true;
        }
        if (category == TestCategory.SCHEDULER) {
            runSchedulerTests(sender, new ArrayList<>());
        } else {
            report(framework.runCategory(category), sender);
        }
        return true;
    }

    private void runSchedulerTests(CommandSender sender, List<TestResult> results) {
        // These tests wait for tick callbacks and must leave the tick thread free.
        Bukkit.getAsyncScheduler().runNow(plugin, task -> {
            results.addAll(framework.runCategory(TestCategory.SCHEDULER));
            Bukkit.getGlobalRegionScheduler().run(plugin, reportTask -> report(results, sender));
        });
    }

    private void report(List<TestResult> results, CommandSender sender) {
        framework.reportResults(results);
        framework.reportResults(results, sender);
        if (resultsFile != null) {
            framework.writeResultsFile(results, resultsFile);
        }
    }

    @Override
    public List<String> onTabComplete(CommandSender sender, Command command, String alias, String[] args) {
        if (args.length != 1) return List.of();

        String prefix = args[0].toUpperCase(Locale.ROOT);
        List<String> completions = new ArrayList<>();
        completions.add("all");
        for (TestCategory cat : TestCategory.values()) {
            completions.add(cat.name().toLowerCase(Locale.ROOT));
        }

        completions.removeIf(s -> !s.toUpperCase(Locale.ROOT).startsWith(prefix));
        return completions;
    }
}
