use std::collections::{BTreeMap, BTreeSet};

use pumpkin_util::{
    permission::{Permission, PermissionDefault, PermissionRegistry},
    text::{TextComponent, click::ClickEvent, color::NamedColor},
};

use crate::command::{
    CommandSource,
    argument_builder::{ArgumentBuilder, argument, command},
    argument_types::core::string::StringArgumentType,
    context::command_context::CommandContext,
    errors::error_types::CommandErrorType,
    node::{CommandExecutor, CommandExecutorResult, dispatcher::CommandDispatcher},
    suggestion::{
        provider::{SuggestionProvider, SuggestionProviderResult},
        suggestions::SuggestionsBuilder,
    },
};

const DESCRIPTION: &str = "Shows the help menu";
const PERMISSION: &str = "minecraft:command.help";
const TOPIC: &str = "topic";
const PAGE_HEIGHT: usize = 9;
const PAGE_WIDTH: usize = 55;
const MAX_FUZZY_TOPIC_LENGTH: usize = 256;

struct Help;
struct VanillaHelp;

impl CommandExecutor for VanillaHelp {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        const FAILED: CommandErrorType<0> = CommandErrorType::new(
            pumpkin_data::translation::java::COMMANDS_HELP_FAILED,
            pumpkin_data::translation::java::COMMANDS_HELP_FAILED,
        );
        let dispatcher = context.server().command_dispatcher.load();
        let source = &context.source;
        let mut lines = if context.arguments.contains_key(TOPIC) {
            let input = StringArgumentType::get(context, TOPIC)?;
            let parsed = dispatcher.parse_input(input, source);
            let last = parsed.context.last_child();
            let node = last
                .nodes
                .last()
                .ok_or_else(|| FAILED.create_without_context())?;
            let target = dispatcher.tree[node.node]
                .redirect()
                .and_then(|r| dispatcher.tree.resolve(r))
                .unwrap_or(node.node);
            let prefix = &input[..node.range.end];
            dispatcher
                .get_usage_of_children(target, source)
                .into_values()
                .map(|usage| format!("/{prefix} {usage}"))
                .collect::<Vec<_>>()
        } else {
            dispatcher
                .get_all_permitted_commands_usage(source)
                .into_iter()
                .filter(|(name, _)| !name.contains(':'))
                .map(|(_, (_, usage))| usage.into_string())
                .collect()
        };
        lines.sort();
        let count = lines.len() as i32;
        for line in lines {
            source.send_feedback(TextComponent::text(line), false);
        }
        Ok(count)
    }
}

fn topic_and_page(input: &str) -> (&str, usize) {
    let input = input.trim();
    let (topic, last) = input.rsplit_once(' ').unwrap_or(("", input));
    if !last.is_empty() && last.bytes().all(|c| c.is_ascii_digit()) {
        (
            topic.trim_end(),
            last.parse::<i32>().unwrap_or(1).max(1) as usize,
        )
    } else {
        (input, 1)
    }
}

// Paper compares only the prefix of the candidate and requires the first letter to match.
fn matches_topic(query: &str, candidate: &str) -> bool {
    if query.is_empty() || query.chars().next() != candidate.chars().next() {
        return false;
    }
    if candidate.starts_with(query) {
        return true;
    }
    let length = query.chars().count();
    if length > MAX_FUZZY_TOPIC_LENGTH || candidate.chars().count() < length {
        return false;
    }
    let prefix = candidate.chars().take(length).collect::<String>();
    strsim::damerau_levenshtein(query, &prefix) < length / 5 + 3
}

fn label(name: &str, value: impl Into<String>) -> TextComponent {
    TextComponent::text(format!("{name}: "))
        .color_named(NamedColor::Gold)
        .add_child(TextComponent::text(value.into()).color_named(NamedColor::White))
}

fn send_page(source: &CommandSource, topic: &str, page: usize, lines: Vec<TextComponent>) {
    let height = if source.output.is_console() {
        lines.len().max(1)
    } else {
        PAGE_HEIGHT
    };
    let pages = lines.len().div_ceil(height).max(1);
    let page = page.min(pages);
    let title = if pages > 1 {
        format!("Help: {topic} ({page}/{pages}) ")
    } else {
        format!("Help: {topic} ")
    };
    let start = "--------- ";
    let end = "-".repeat(PAGE_WIDTH.saturating_sub(start.len() + title.chars().count()));
    let header = TextComponent::text(start)
        .color_named(NamedColor::Yellow)
        .add_child(TextComponent::text(title).color_named(NamedColor::White))
        .add_child(TextComponent::text(end).color_named(NamedColor::Yellow));
    source.send_message(header);
    for line in lines.into_iter().skip((page - 1) * height).take(height) {
        source.send_message(line);
    }
}

fn command_help(
    dispatcher: &CommandDispatcher,
    source: &CommandSource,
    name: &str,
    commands: &BTreeMap<&str, &str>,
) -> Option<Vec<TextComponent>> {
    let (root, args) = name.split_once(' ').unwrap_or((name, ""));
    if !commands.contains_key(root) {
        return None;
    }
    let primary = dispatcher.primary_command_name(root);
    let (description, usage) = dispatcher.get_permitted_command_usage(source, &primary)?;
    let mut lines = Vec::new();
    if primary != root {
        lines.push(
            TextComponent::text("Alias for ")
                .color_named(NamedColor::Yellow)
                .add_child(
                    TextComponent::text(format!("/{primary}")).color_named(NamedColor::White),
                ),
        );
    }
    lines.push(label("Description", description));
    let id = if args.is_empty() {
        dispatcher.tree.get(&primary)?.into()
    } else {
        let parsed = dispatcher.parse_input(name, source);
        if parsed.reader.peek().is_some() {
            return None;
        }
        parsed.context.last_child().nodes.last()?.node
    };
    let usages = dispatcher.get_usage_of_children(id, source);
    let syntax = if primary == "help" && args.is_empty() {
        "/help <pageNumber>\n/help <topic>\n/help <topic> <pageNumber>".to_owned()
    } else if !args.is_empty() || (usages.len() > 1 && dispatcher.tree[id].command().is_none()) {
        let prefix = if args.is_empty() { &primary } else { name };
        let mut variants: Vec<_> = usages
            .values()
            .map(|child| format!("/{prefix} {child}"))
            .collect();
        if variants.is_empty() {
            variants.push(format!("/{name}"));
        }
        variants.sort();
        variants.join("\n")
    } else {
        usage.into_string()
    };
    for (i, line) in syntax.lines().enumerate() {
        let entry = if i == 0 {
            label("Usage", line)
        } else {
            TextComponent::text(line.to_owned())
        };
        lines.push(entry.click_event(ClickEvent::SuggestCommand {
            command: format!("/{name} ").into(),
        }));
    }
    let mut aliases = dispatcher.tree_alias_names(&primary);
    aliases.retain(|alias| !alias.contains(':') && commands.contains_key(alias.as_str()));
    if !aliases.is_empty() {
        aliases.sort();
        lines.push(label("Aliases", aliases.join(", ")));
    }
    Some(lines)
}

fn plugin_for<'a>(dispatcher: &'a CommandDispatcher, name: &str) -> Option<&'a str> {
    let id = dispatcher.tree.get(name)?;
    dispatcher.tree[id].meta.source.as_deref().or_else(|| {
        if name.contains(':') {
            return None;
        }
        Some(match name {
            "help" => "Bukkit",
            "plugins" | "version" | "mspt" | "tps" => "Paper",
            "plugin" | "pumpkin" => "Pumpkin",
            "vantage" => "Vantage",
            _ => "Minecraft",
        })
    })
}

fn index_entry(name: &str, description: &str, player: bool) -> TextComponent {
    let description = description.lines().next().unwrap_or_default();
    let space = PAGE_WIDTH.saturating_sub(name.chars().count() + 2);
    let short = if player && description.chars().count() > space {
        format!(
            "{}...",
            description
                .chars()
                .take(space.saturating_sub(3))
                .collect::<String>()
        )
    } else {
        description.to_owned()
    };
    label(name, short).click_event(ClickEvent::RunCommand {
        command: format!("/help {name}").into(),
    })
}

impl CommandExecutor for Help {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let source = &context.source;
        let dispatcher = context.server().command_dispatcher.load();
        let commands = dispatcher.get_all_permitted_commands(source);
        let input = if context.arguments.contains_key(TOPIC) {
            StringArgumentType::get(context, TOPIC)?
        } else {
            ""
        };
        let (topic, page) = topic_and_page(input);
        let query = topic
            .strip_prefix('/')
            .unwrap_or(topic)
            .to_ascii_lowercase();
        if let Some(lines) = command_help(&dispatcher, source, &query, &commands) {
            send_page(source, &format!("/{query}"), page, lines);
            return Ok(1);
        }

        let player = source.output.is_player();
        let mut lines = Vec::new();
        let aliases = query == "aliases";
        let index = topic.is_empty();
        let plugin = commands
            .keys()
            .filter_map(|name| plugin_for(&dispatcher, name))
            .find(|name| name.eq_ignore_ascii_case(&query));
        let searching = !index && !aliases && plugin.is_none();
        let mut plugins = BTreeSet::new();
        let mut has_aliases = false;
        for (&name, &description) in &commands {
            if name.contains(':') && !query.contains(':') {
                continue;
            }
            let primary = dispatcher.primary_command_name(name);
            if primary != name {
                has_aliases = true;
                if aliases || (searching && matches_topic(&query, name)) {
                    lines.push(index_entry(
                        &format!("/{name}"),
                        &format!("Alias for /{primary}"),
                        player,
                    ));
                }
                continue;
            }
            let owner = plugin_for(&dispatcher, name);
            if let Some(owner) = owner {
                plugins.insert(owner);
            }
            if index
                || plugin.is_some_and(|p| Some(p) == owner)
                || (searching && matches_topic(&query, name))
            {
                lines.push(index_entry(&format!("/{name}"), description, player));
            }
        }
        let count = lines.len();
        let title = if index {
            let mut topics = vec![
                TextComponent::text("Use /help [n] to get page n of help.")
                    .color_named(NamedColor::Gray),
            ];
            if has_aliases {
                topics.push(index_entry("Aliases", "Lists command aliases", player));
            }
            for name in plugins {
                topics.push(index_entry(
                    name,
                    &format!("All commands for {name}"),
                    player,
                ));
            }
            topics.append(&mut lines);
            lines = topics;
            "Index"
        } else if lines.is_empty() {
            source.send_message(
                TextComponent::text(format!("No help for {topic}")).color_named(NamedColor::Red),
            );
            return Ok(0);
        } else if aliases {
            "Aliases"
        } else if let Some(plugin) = plugin {
            lines.insert(
                0,
                TextComponent::text(format!("Below is a list of all {plugin} commands:"))
                    .color_named(NamedColor::Gray),
            );
            plugin
        } else {
            lines.insert(
                0,
                TextComponent::text(format!("Search for: {topic}")).color_named(NamedColor::Gray),
            );
            "Search"
        };
        send_page(source, title, page, lines);
        Ok(count as i32)
    }
}

impl SuggestionProvider for Help {
    fn suggest(
        &self,
        context: &CommandContext,
        mut builder: SuggestionsBuilder,
    ) -> SuggestionProviderResult {
        if builder.remaining().contains(' ') {
            return builder.build();
        }
        let dispatcher = context.server().command_dispatcher.load();
        let commands = dispatcher.get_all_permitted_commands(&context.source);
        let mut topics = BTreeSet::new();
        for &name in commands.keys() {
            if name.contains(':') && !builder.remaining().contains(':') {
                continue;
            }
            topics.insert(name);
            if dispatcher.primary_command_name(name) != name {
                topics.insert("Aliases");
            }
            if let Some(owner) = plugin_for(&dispatcher, name) {
                topics.insert(owner);
            }
        }
        let prefix = builder
            .remaining_lowercase()
            .trim_start_matches('/')
            .to_owned();
        for topic in topics {
            if topic.to_ascii_lowercase().starts_with(&prefix) {
                builder = builder.suggest(topic.to_owned());
            }
        }
        builder.build()
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    dispatcher.register(
        command("minecraft:help", "Shows command usage")
            .requires(PERMISSION)
            .then(argument(TOPIC, StringArgumentType::GreedyPhrase).executes(VanillaHelp))
            .executes(VanillaHelp),
    );
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Allow,
    ));
    dispatcher.register_with_aliases(
        command("help", DESCRIPTION)
            .requires(PERMISSION)
            .then(
                argument(TOPIC, StringArgumentType::GreedyPhrase)
                    .suggests(Help)
                    .executes(Help),
            )
            .executes(Help),
        &["?"],
    );
}
