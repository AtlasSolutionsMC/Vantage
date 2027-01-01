use std::collections::BTreeMap;
use std::fmt::Write;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use toml::Value;

const FIELDS: &[(&str, &str, &str)] = &[
    ("level-seed", "seed", "str"),
    ("difficulty", "default_difficulty", "enum"),
    ("op-permission-level", "op_permission_level", "int"),
    ("hardcore", "hardcore", "bool"),
    ("gamemode", "default_gamemode", "enum"),
    ("force-gamemode", "force_gamemode", "bool"),
    ("level-name", "default_level_name", "str"),
    ("white-list", "white_list", "bool"),
    ("enforce-whitelist", "enforce_whitelist", "bool"),
    ("accepts-transfers", "accepts_transfers", "bool"),
    ("allow-flight", "allow_flight", "bool"),
    ("spawn-protection", "spawn_protection", "int"),
    ("status-contact-details", "status_contact_details", "str"),
    ("initial-enabled-packs", "initial_enabled_packs", "list"),
    ("initial-disabled-packs", "initial_disabled_packs", "list"),
    ("enable-query", "networking.query.enabled", "bool"),
    ("online-mode", "networking.java.online_mode", "bool"),
    ("max-players", "networking.java.max_players", "int"),
    ("view-distance", "networking.java.view_distance", "int"),
    (
        "simulation-distance",
        "networking.java.simulation_distance",
        "int",
    ),
    ("motd", "networking.java.motd", "str"),
    (
        "network-compression-threshold",
        "networking.java.compression.threshold",
        "threshold",
    ),
    (
        "prevent-proxy-connections",
        "networking.java.authentication.prevent_proxy_connections",
        "bool",
    ),
    (
        "broadcast-console-to-ops",
        "commands.broadcast_console_to_ops",
        "bool",
    ),
];

fn put(root: &mut Value, path: &str, value: Value) {
    let mut node = root;
    let mut keys = path.split('.').peekable();
    while let Some(key) = keys.next() {
        if !node.is_table() {
            *node = Value::Table(toml::Table::new());
        }
        if let Some(table) = node.as_table_mut() {
            if keys.peek().is_none() {
                table.insert(key.to_string(), value);
                return;
            }
            node = table
                .entry(key.to_string())
                .or_insert_with(|| Value::Table(toml::Table::new()));
        } else {
            return;
        }
    }
}
fn get<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(root, |v, key| v.get(key))
}

fn unescape(raw: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('f') => out.push('\u{000c}'),
            Some('u') => {
                let mut units = Vec::new();
                for _ in 0..4 {
                    let digit = chars
                        .next()
                        .and_then(|c| c.to_digit(16))
                        .ok_or("invalid Unicode escape")?;
                    units.push(digit as u16);
                }
                let unit = units.iter().fold(0u16, |v, d| (v << 4) | d);
                if (0xd800..=0xdbff).contains(&unit) {
                    if chars.next() != Some('\\') || chars.next() != Some('u') {
                        return Err("invalid Unicode surrogate".into());
                    }
                    let mut low = 0u16;
                    for _ in 0..4 {
                        low = (low << 4)
                            | chars
                                .next()
                                .and_then(|c| c.to_digit(16))
                                .ok_or("invalid Unicode escape")?
                                as u16;
                    }
                    let decoded = char::decode_utf16([unit, low])
                        .next()
                        .and_then(Result::ok)
                        .ok_or("invalid Unicode surrogate")?;
                    out.push(decoded);
                } else {
                    out.push(char::from_u32(u32::from(unit)).ok_or("invalid Unicode escape")?);
                }
            }
            Some(c) => out.push(c),
            None => out.push('\\'),
        }
    }
    Ok(out)
}

fn parse_lines(source: &str) -> Result<BTreeMap<String, (String, usize)>, String> {
    let mut result = BTreeMap::new();
    let mut lines = source.lines().enumerate();
    while let Some((line, physical)) = lines.next() {
        let mut logical = physical
            .trim_start_matches([' ', '\t', '\u{000c}'])
            .to_string();
        if logical.is_empty() || logical.starts_with(['#', '!']) {
            continue;
        }
        loop {
            let count = logical.chars().rev().take_while(|c| *c == '\\').count();
            if count % 2 == 0 {
                break;
            }
            logical.pop();
            if let Some((_, next)) = lines.next() {
                logical.push_str(next.trim_start_matches([' ', '\t', '\u{000c}']));
            } else {
                break;
            }
        }
        let mut escaped = false;
        let mut end = logical.len();
        for (idx, c) in logical.char_indices() {
            if !escaped && (c == '=' || c == ':' || matches!(c, ' ' | '\t' | '\u{000c}')) {
                end = idx;
                break;
            }
            escaped = c == '\\' && !escaped;
        }
        let key = unescape(&logical[..end])
            .map_err(|e| format!("server.properties line {}: {e}", line + 1))?;
        let mut value = logical[end..].trim_start_matches([' ', '\t', '\u{000c}']);
        if value.starts_with(['=', ':']) {
            value = &value[1..];
        }
        value = value.trim_start_matches([' ', '\t', '\u{000c}']);
        let value =
            unescape(value).map_err(|e| format!("server.properties line {}: {e}", line + 1))?;
        result.insert(key, (value, line + 1));
    }
    Ok(result)
}

pub fn apply(source: &str, config: &mut Value) -> Result<(), String> {
    let props = parse_lines(source)?;
    for &(key, path, kind) in FIELDS {
        let Some((raw, line)) = props.get(key) else {
            continue;
        };
        let invalid = || format!("server.properties line {line}: invalid setting {key}");
        let value = match kind {
            "bool" => match raw.to_ascii_lowercase().as_str() {
                "true" => Value::Boolean(true),
                "false" => Value::Boolean(false),
                _ => return Err(invalid()),
            },
            "int" => Value::Integer(raw.parse().map_err(|_| invalid())?),
            "enum" => {
                let lower = raw.to_ascii_lowercase();
                let mut chars = lower.chars();
                let first = chars.next().ok_or_else(invalid)?.to_ascii_uppercase();
                Value::String(format!("{first}{}", chars.as_str()))
            }
            "list" => Value::Array(if raw.is_empty() {
                vec![]
            } else {
                raw.split(',')
                    .map(|s| Value::String(s.trim().to_string()))
                    .collect()
            }),
            "threshold" => {
                let threshold: i64 = raw.parse().map_err(|_| invalid())?;
                if threshold < -1 {
                    return Err(invalid());
                }
                put(
                    config,
                    "networking.java.compression.enabled",
                    Value::Boolean(threshold >= 0),
                );
                if threshold == -1 {
                    continue;
                }
                Value::Integer(threshold)
            }
            _ => Value::String(raw.clone()),
        };
        put(config, path, value);
    }
    if props.contains_key("server-ip") || props.contains_key("server-port") {
        let old = get(config, "networking.java.address")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<SocketAddr>().ok())
            .unwrap_or_else(|| SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 25565));
        let ip = if let Some((raw, line)) = props.get("server-ip") {
            if raw.is_empty() {
                IpAddr::V4(Ipv4Addr::UNSPECIFIED)
            } else {
                raw.trim_matches(['[', ']']).parse().map_err(|_| {
                    format!("server.properties line {line}: invalid setting server-ip")
                })?
            }
        } else {
            old.ip()
        };
        let port = if let Some((raw, line)) = props.get("server-port") {
            raw.parse::<u16>().map_err(|_| {
                format!("server.properties line {line}: invalid setting server-port")
            })?
        } else {
            old.port()
        };
        put(
            config,
            "networking.java.address",
            Value::String(SocketAddr::new(ip, port).to_string()),
        );
    }
    for key in props.keys() {
        if key != "server-ip" && key != "server-port" && !FIELDS.iter().any(|(k, _, _)| k == key) {
            tracing::warn!("Unsupported server.properties setting: {key}");
        }
    }
    Ok(())
}

fn remove(root: &mut Value, path: &str) -> Option<Value> {
    let (parent, key) = path.rsplit_once('.').unwrap_or(("", path));
    let mut node = root;
    if !parent.is_empty() {
        for part in parent.split('.') {
            node = node.get_mut(part)?;
        }
    }
    node.as_table_mut()?.remove(key)
}
fn escape(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{000c}' => out.push_str("\\f"),
            ' ' if i == 0 => out.push_str("\\ "),
            _ => out.push(c),
        }
    }
    out
}

pub fn extract(config: &mut Value) -> Result<String, String> {
    let mut output = String::from("# Vantage Java server settings\n");
    for &(key, path, kind) in FIELDS {
        // Java's comma-delimited format cannot represent these names losslessly.
        // Keep the complete list in the advanced file instead.
        if kind == "list"
            && get(config, path)
                .and_then(Value::as_array)
                .is_some_and(|items| {
                    items.iter().any(|item| {
                        item.as_str()
                            .is_none_or(|s| s.is_empty() || s.contains(',') || s.trim() != s)
                    })
                })
        {
            continue;
        }
        let value = if kind == "threshold" {
            if get(config, "networking.java.compression.enabled").and_then(Value::as_bool)
                == Some(false)
            {
                Some(Value::Integer(-1))
            } else {
                remove(config, path)
            }
        } else {
            remove(config, path)
        };
        let Some(value) = value else {
            continue;
        };
        let raw = match value {
            Value::String(s) if kind == "enum" => s.to_ascii_lowercase(),
            Value::String(s) => s,
            Value::Boolean(b) => b.to_string(),
            Value::Integer(n) => n.to_string(),
            Value::Array(a) => a
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(","),
            _ => return Err(format!("cannot serialize property {key}")),
        };
        writeln!(output, "{key}={}", escape(&raw)).map_err(|e| e.to_string())?;
    }
    if let Some(Value::String(address)) = remove(config, "networking.java.address") {
        let addr: SocketAddr = address.parse().map_err(|_| "invalid Java address")?;
        let ip = if addr.ip() == IpAddr::V4(Ipv4Addr::UNSPECIFIED) {
            String::new()
        } else {
            addr.ip().to_string()
        };
        writeln!(output, "server-ip={ip}\nserver-port={}", addr.port())
            .map_err(|e| e.to_string())?;
    }
    Ok(output)
}
pub fn property_for(path: &str) -> Option<&'static str> {
    if path == "networking.java.address" {
        return Some("server-port");
    }
    if path == "networking.java.compression.enabled" {
        return Some("network-compression-threshold");
    }
    FIELDS
        .iter()
        .find(|(_, p, _)| *p == path)
        .map(|(name, _, _)| *name)
}
