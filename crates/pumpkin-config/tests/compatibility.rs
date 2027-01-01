#![allow(clippy::unwrap_used, clippy::panic)]
use pumpkin_config::{LoadConfiguration, PumpkinConfig, load_server_config, migrate_config};
use std::{fs, path::Path};
use toml::Value;

fn compare(input: &Value, output: &Value, path: &str) -> usize {
    let Some(table) = input.as_table() else {
        assert!(input == output, "value changed at {path}");
        return 1;
    };
    table
        .iter()
        .map(|(name, value)| {
            let key = format!("{path}.{name}");
            compare(
                value,
                output.get(name).unwrap_or_else(|| panic!("missing {key}")),
                &key,
            )
        })
        .sum()
}

fn check_legacy(source: &str) -> usize {
    let original: Value = toml::from_str(source).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let file = root.join("pumpkin.toml");
    fs::write(&file, source).unwrap();
    let before = Value::try_from(load_server_config(root).unwrap()).unwrap();
    let count = compare(&original, &before, "");
    assert!(
        fs::read_to_string(&file).unwrap() == source,
        "original content differs"
    );
    assert!(!root.join("server.properties").exists());
    let reference = tempfile::tempdir().unwrap();
    fs::write(reference.path().join("pumpkin.toml"), source).unwrap();
    let old = Value::try_from(PumpkinConfig::load(reference.path())).unwrap();
    compare(&original, &old, "");
    migrate_config(root).unwrap();
    migrate_config(root).unwrap();
    assert!(!file.exists());
    let backup = fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|f| f.path().join("original.toml"))
        .find(|f| f.is_file())
        .unwrap();
    assert!(
        fs::read_to_string(backup).unwrap() == source,
        "original content differs"
    );
    for _ in 0..2 {
        let after = Value::try_from(load_server_config(root).unwrap()).unwrap();
        assert_eq!(compare(&original, &after, ""), count);
        if count == 170 {
            assert!(before == after, "effective settings changed");
        }
    }
    count
}

#[test]
#[ignore = "requires a local legacy configuration fixture"]
fn existing_170_settings() {
    let path = std::env::var_os("VANTAGE_LEGACY_FIXTURE").unwrap();
    assert_eq!(
        check_legacy(&fs::read_to_string(Path::new(&path)).unwrap()),
        170
    );
}

#[test]
fn ipv6_wildcard_and_disabled_compression() {
    check_legacy(
        "[networking.java]\naddress = '[::]:25567'\n[networking.java.compression]\nenabled = false\nthreshold = 987\n",
    );
}

#[test]
fn mixed_sources_remain_live() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("server.properties"), "server-port=23456\n").unwrap();
    for state in [false, true] {
        fs::write(
            root.join("pumpkin.toml"),
            format!("[pvp]\nenabled={state}\n[networking.java]\naddress='[::1]:25565'\n"),
        )
        .unwrap();
        let c = load_server_config(root).unwrap();
        assert_eq!(c.advanced.pvp.enabled, state);
        assert_eq!(
            c.advanced.networking.java.address.to_string(),
            "[::1]:23456"
        );
    }
}

#[test]
fn migration_preserves_pack_names_with_commas() {
    check_legacy("initial_enabled_packs = ['vanilla','file/world,one']\n");
}

#[test]
#[ignore = "requires a local legacy configuration fixture"]
fn each_legacy_field_is_consumed() {
    // A default-valued field could compare equal even if the reader ignored it.
    // Feed an incompatible type at each path separately to detect silent omissions.
    fn visit(value: &Value, prefix: &str, keys: &mut Vec<String>) {
        if let Some(table) = value.as_table() {
            for (key, sub) in table {
                visit(sub, &format!("{prefix}{key}."), keys);
            }
        } else {
            keys.push(prefix.trim_end_matches('.').into());
        }
    }
    let file = std::env::var_os("VANTAGE_LEGACY_FIXTURE").unwrap();
    let doc: Value = toml::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut keys = Vec::new();
    visit(&doc, "", &mut keys);
    assert_eq!(keys.len(), 170);
    let mut missed = Vec::new();
    for key in keys {
        fs::write(
            root.join("pumpkin.toml"),
            format!("{key} = {{ invalid_marker = true }}\n"),
        )
        .unwrap();
        if load_server_config(root).is_ok() {
            missed.push(key);
        }
    }
    assert!(
        missed.is_empty(),
        "fields accepted invalid tables: {missed:?}"
    );
}

#[test]
fn config_precedence_and_world_inheritance() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("config")).unwrap();
    fs::write(
        root.join("pumpkin.toml"),
        "[networking.java]\nmax_players=41\n[pvp]\nenabled=false\n",
    )
    .unwrap();
    fs::write(
        root.join("config/pumpkin.yml"),
        "networking:\n  java:\n    max_players: 42\npvp:\n  knockback: false\n",
    )
    .unwrap();
    fs::write(
        root.join("server.properties"),
        "max-players=43\nmotd=\\uD83C\\uDF0D\\\n  Hello\n",
    )
    .unwrap();
    fs::write(
        root.join("vantage.yaml"),
        r"
settings:
  pvp:
    enabled: true
unsupported-settings:
  allow-tripwire-duplication: true
world-settings:
  default:
    mobs:
      creeper:
        max_health: 35.0
        ridable: true
  worlds:
    creative:
      mobs:
        minecraft:creeper:
          ridable: false
",
    )
    .unwrap();
    let (cfg, game) = pumpkin_config::load_configuration_bundle(root).unwrap();
    assert_eq!(cfg.advanced.networking.java.max_players, 43);
    assert_eq!(cfg.advanced.networking.java.motd, "\u{1F30D}Hello");
    assert!(cfg.advanced.pvp.enabled);
    assert!(!cfg.advanced.pvp.knockback);
    assert_eq!(
        game.unsupported_settings.allow_tripwire_disarming_exploits,
        Some(true)
    );
    let creative = game.resolve_world_settings("creative");
    let mob = &creative.mobs["minecraft:creeper"];
    assert_eq!(mob.max_health, Some(35.0));
    assert_eq!(mob.ridable, Some(false));
    assert_eq!(
        game.resolve_world_settings("survival").mobs["minecraft:creeper"].ridable,
        Some(true)
    );
}

#[test]
fn failed_migration_keeps_original_and_never_overwrites() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let file = root.join("pumpkin.toml");
    fs::write(&file, "hardcore=true\n").unwrap();
    let other = root.join("vantage.yaml");
    fs::write(&other, "# user settings\n").unwrap();
    assert!(migrate_config(root).is_err());
    assert_eq!(fs::read_to_string(other).unwrap(), "# user settings\n");
    assert_eq!(fs::read_to_string(file).unwrap(), "hardcore=true\n");
    assert!(!root.join("server.properties").exists());
}

#[test]
fn interrupted_migration_does_not_remove_user_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let name = ".vantage-config-backup-123-45";
    let backup = root.join(name);
    fs::create_dir(&backup).unwrap();
    fs::write(backup.join("original.toml"), "hardcore=true\n").unwrap();
    fs::write(backup.join("expected-0"), "hardcore=true\n").unwrap();
    let journal = root.join(".vantage-config-migration");
    fs::write(&journal, name).unwrap();
    let props = root.join("server.properties");
    fs::write(&props, "hardcore=false\n").unwrap();
    assert!(load_server_config(root).is_err());
    assert_eq!(fs::read_to_string(&props).unwrap(), "hardcore=false\n");
    assert!(journal.exists());
    fs::write(&props, "hardcore=true\n").unwrap();
    assert!(load_server_config(root).unwrap().basic.hardcore);
    assert!(!journal.exists());
    assert!(!props.exists());
    assert_eq!(
        fs::read_to_string(root.join("pumpkin.toml")).unwrap(),
        "hardcore=true\n"
    );
}

#[test]
fn per_dimension_settings_are_isolated() {
    use pumpkin_config::world_files::{load_dimension_config, load_world_defaults};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let base = PumpkinConfig::default().advanced.world;
    let defaults = load_world_defaults(root, &base, true).unwrap();
    let world = root.join("world");
    let end = world.join("dimensions/minecraft/the_end");
    fs::create_dir_all(&end).unwrap();
    let path = end.join("pumpkin-world.yml");
    fs::write(
        &path,
        format!(
            "region_tick_scheduler: {}\n",
            !defaults.region_tick_scheduler
        ),
    )
    .unwrap();
    let custom = load_dimension_config(&world, "minecraft:the_end", &defaults).unwrap();
    assert_ne!(custom.region_tick_scheduler, defaults.region_tick_scheduler);
    let other = load_dimension_config(&world, "minecraft:overworld", &defaults).unwrap();
    assert_eq!(other.region_tick_scheduler, defaults.region_tick_scheduler);
    assert!(load_dimension_config(&world, "minecraft:../other", &defaults).is_err());
    fs::write(path, "unknown-field: true\n").unwrap();
    assert!(load_dimension_config(&world, "minecraft:the_end", &defaults).is_err());
}

#[test]
fn invalid_config_and_lock_conflicts_fail_closed() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("pumpkin.toml"), "hardcore=true\n").unwrap();
    let lock = pumpkin_config::acquire_config_lock(root).unwrap();
    assert!(migrate_config(root).is_err());
    drop(lock);
    fs::write(root.join("server.properties"), "server-port=65536\n").unwrap();
    assert!(load_server_config(root).is_err());
    assert!(!root.join("vantage.yaml").exists());
}
