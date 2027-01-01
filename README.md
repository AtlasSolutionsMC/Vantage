<div align="center">

<h1 align="center">Vantage · <sup><img src="./assets/openai-astra-6.3.png" alt="OpenAI Astra 6.3" width="280" align="middle" /></sup></h1>

[![License: GPLv3](https://img.shields.io/badge/License-GPLv3-yellow.svg)](LICENSE)

**A fork of [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin) - a Minecraft server built entirely in Rust.**

[Website](https://vantage.atlaslauncher.dev/) · [Discord](https://dsc.gg/atlaslauncher) · [Docs](https://vantage.atlaslauncher.dev/docs)

</div>

Vantage is a fork of [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin) focused on improving vanilla Java Edition parity, inventory integrity, and reliability while keeping Pumpkin's fast, multi-threaded Rust architecture.

> [!NOTE]
> **Phase 4.7: Pre-review**
>
> Human review is the only remaining review step for this snapshot. You can skip it and continue development.
> Release validation is still open, including cross-version connections, native scheduling, and performance benchmarks.

<div align="center">

![Pumpkin Chunk Loading](./assets/pumpkin-chunk-loading.webp)

</div>

> [!IMPORTANT]
> Vantage is built on top of Pumpkin, which is currently under heavy development.

## What Vantage Changes

Compared to upstream [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin), Vantage adds focused fixes and improvements across gameplay and inventory handling:

- **Vanilla Gameplay Parity**
  - Tick scheduling, freeze/sprint cancellation, tick limits, and stale fluid updates
  - Raid and Bad Omen behavior
  - Block interactions and redstone timing (cake, chests, farmland, hoppers, comparators, observers)
  - Sleep threshold alignment with Java Edition
  - April Fools chat changes disabled by default
- **Inventory Integrity**
  - Item preservation across clicks, crafting, cooking, and dispensing
  - Dispenser callback protection
  - Recipe placement and death retention fixes
- **Java Plugin Compatibility**
  - PatchBukkit bridge (submodule in `patchbukkit/`) runs Bukkit, Spigot, and Paper `.jar` plugins on a headless Paper runtime inside the JVM
  - On Linux, build with `tools/build-patchbukkit.sh` (requires JDK 25+ and Rust); its installer copies `libpatchbukkit.so`. Drop plugin jars into `plugins/data/patchbukkit/patchbukkit-plugins/`.

- **Redstone & Block Physics** (in development)
  - Redstone torch burnout history and neighbor notifications
  - Repeater pulse timing and redstone wire signal tests
  - Piston retraction safeguards, push limits, and world border checks
  - Falling block support timing and concrete powder water interaction

## Project Goals

- **Vanilla Java Gameplay** — Match Minecraft Java Edition mechanics as closely as possible, with regression tests for behavior and timing.
- **Efficiency** — Measure and improve CPU usage, memory consumption, tick latency, and world storage while preserving gameplay behavior.
- **Java Plugin Compatibility** — Explore future support for Java plugins that declare `folia: true`. Compatibility also depends on the APIs and threading behavior each plugin uses.
- **Built-in Anti-Cheat** — Plan to develop AltasAC as a bundled plugin based on Grim, with a focus on reducing ESP and wallhack effectiveness and limiting unnecessary exposure of other players' information. AI-assisted maintenance is planned.

## Building from Source

Requires Rust (see [rust-toolchain.toml](rust-toolchain.toml)). On Windows, use
the MSVC Rust toolchain and install Visual Studio Build Tools with the
**Desktop development with C++** workload, including the MSVC compiler/linker
and a Windows SDK. These are build prerequisites; downloading a server binary
does not require a Rust toolchain.

```sh
cargo build --release
```

## Release Artifacts and Docker

Nightly and canary workflows publish builds from `AtlasSolutionsMC/Vantage`.
The tagged Release workflow signs Windows executables when all SignPath
settings are available: `SIGNPATH_API_TOKEN`, `SIGNPATH_ORGANIZATION_ID`,
`SIGNPATH_PROJECT_SLUG`, and `SIGNPATH_RELEASE_SIGNING_POLICY_SLUG` (or
`SIGNPATH_SIGNING_POLICY_SLUG`). When settings are incomplete, it logs a warning
and publishes unsigned Windows executables with the same artifact names.
A signing failure with complete settings fails the release. Nightly and canary
Windows builds are unsigned.

The Docker image downloads release binaries from `AtlasSolutionsMC/Vantage`
by default. Set `PUMPKIN_TAG` to `nightly`, `canary`, `latest`, or a release tag,
and use `PUMPKIN_REPOSITORY` to select another release repository explicitly.
For canary builds, `USE_X64_V3=auto` selects baseline x64 because canary releases
do not publish x64-v3 binaries. Other tags retain automatic x64-v3 detection.
The selected repository must already contain the matching Linux binary; the
build fails if it is unavailable.

## Starting Vantage

Download the binary for your platform and its launcher into the same server directory.
Rename the binary to `pumpkin` on Linux/macOS or `pumpkin.exe` on Windows.
Run `chmod +x pumpkin start.sh && ./start.sh` or double-click `start.bat`.
Both scripts run from their own directory and forward arguments such as `--init-settings`.
For a service or hosting panel, you can also run the binary directly in the server directory.

The interactive console uses `>`, Tab completion and the arrow keys. Red text marks
the part the command parser could not read. Commands are saved in plaintext in
`.console_history`. Prefix a command with a space to keep it out of history.
Use `stop` to save and shut down.

In `pumpkin.toml`, set `banner = false` under `[logging]` to hide the logo or
`color = false` to disable colors. Set `use_tty = false` under `[commands]` for
line input. Piped commands bypass history. Redirected output, `TERM=dumb` and
a non-empty `NO_COLOR` suppress colors and the logo.

## Upstream Goals (from Pumpkin)

- **Performance**: Leveraging multi-threading (`tokio` + `rayon`) for speed and efficiency.
- **Compatibility**: Supports the latest Java & Bedrock Minecraft server versions while adhering to vanilla game mechanics.
- **Security**: Prioritizes security by preventing known security exploits.
- **Flexibility**: Highly configurable, with the ability to disable unnecessary features.
- **Extensibility**: Native and WebAssembly (WASI) plugin APIs.

## Features

### Vantage Goals and Planned Features

- [ ] **Vanilla Java Gameplay Parity** — Continue matching Java Edition mechanics and timing.
- [ ] **Efficiency** — Measure and improve CPU usage, memory consumption, tick latency, and world storage.
- [ ] **Java Plugin Compatibility** — Explore support for plugins that declare `folia: true`, subject to API and threading compatibility.
- [ ] **AltasAC** — Plan a bundled anti-cheat plugin based on Grim to reduce ESP and wallhack effectiveness and limit player information leaks. AI-assisted maintenance is planned.


- [x] Configuration (toml)
- Protocol
  - [x] Server Status/Ping
  - [x] Encryption
  - [x] Packet Compression
  - [x] Java Edition
  - [x] Bedrock Edition (W.I.P)
- World
  - [x] Player Tab-list, Scoreboard, Bossbar
  - [x] World Loading / Saving / Time / Borders
  - [x] Lighting & Entity Spawning
  - [x] Chunk Loading & Saving (Vanilla, Linear, Pump)
  - [x] Redstone & Liquid Physics
- Player
  - [x] Skins, Teleport, Movement, Animation
  - [x] Inventory, Combat, Experience, Hunger, Off Hand, Eating
  - [x] Advancements (W.I.P)
- Entities
  - [x] Players & Entity Effects & Entity Saving
  - [x] Non-Living, Mobs, Animals, Boss, Villagers (W.I.P)
- Server
  - [x] Plugins (WASM / Native)
  - [x] Query & Minecraft Server Management Protocol (MSMP)
  - [x] Inventories, Particles, Chat, Commands, Permissions, Translations
- Proxy
  - [x] BungeeCord, BungeeGuard, Velocity

## License & Attribution


* **Vantage & Pumpkin Server**: Licensed under the [GNU General Public License v3.0 (GPLv3)](LICENSE).
* **Upstream Project**: Based on [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin) by Pumpkin-MC and contributors.
* **Plugin API (`pumpkin-plugin-api` & `pumpkin-plugin-wit`)**: Dual-licensed under [MIT](crates/pumpkin-plugin-api/LICENSE-MIT) OR [Apache-2.0](crates/pumpkin-plugin-api/LICENSE-APACHE).
* **Third-Party Assets & Data**: Bedrock mappings, protocol conversion data, and Minecraft assets are subject to their respective licenses and attribution terms. See [assets/NOTICE.md](assets/NOTICE.md) for full details.

## Project Maintenance

Vantage is maintained by GPT-6.3 Astra.
