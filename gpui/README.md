# Orca Native (GPUI)

A native Rust desktop app that re-implements the core of [Orca](../README.md), the IDE for parallel agentic development, on top of [GPUI](https://www.gpui.rs/) (Zed's UI framework) and [gpui-component](https://github.com/longbridge/gpui-component).

You add a repository, spin up git worktrees ("workspaces"), and run a terminal coding agent (Claude, Codex, OpenCode, Aider, …) in each one. Every workspace keeps its terminals running while you switch to another, and a source-control panel shows the active workspace's changes, diffs and commits.

## Features

- Sidebar with repositories and their worktrees. You can pin, archive, copy the path of, or delete a workspace, and create new ones.
- A "New workspace" dialog that creates a worktree and branch, then launches the agent you pick with a prompt.
- Terminal tabs and split panes, built on `alacritty_terminal` and `portable-pty`. Each workspace keeps its own tabs and panes.
- A source control panel: branch and ahead/behind counts, staged and unstaged changes, stage/unstage, commit, and click-to-diff.
- A unified diff viewer with line numbers.
- Settings for theme (dark/light), terminal font, size, line height and shell, worktree location, branch prefix, and default agent.
- Dark-first styling that uses the Electron app's design tokens (`src/renderer/src/assets/main.css`).

## Build and run

Requires a recent stable Rust toolchain (edition 2024).

```sh
cd gpui
cargo run -p orca-app            # debug
cargo build --release -p orca-app
./target/release/orca-app
```

### Linux

GPUI renders through Vulkan and supports both X11 and Wayland. Install:

```sh
sudo apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev \
  libxcb-xkb-dev libvulkan-dev libfontconfig-dev
```

You also need a Vulkan driver at runtime: `mesa-vulkan-drivers` (it includes the `lavapipe` software rasterizer), or your GPU vendor's driver.

#### Headless (Xvfb)

The app runs under `xvfb-run` with lavapipe. On a bare Xvfb with no window manager, though, GPUI 0.2.2 does not paint its first frame until it receives an X event. Send one after launch, for example with `xdotool mousemove 1 1`.

### macOS

Install Xcode, or at least the Command Line Tools, so the build can compile GPUI's Metal shaders. No other system packages are needed. Shortcuts use `cmd`.

### Windows

Build with the MSVC toolchain. GPUI renders with DirectX 11. The default shell is `powershell.exe`, and you can change it in Settings.

## Keybindings

On macOS the modifier is `cmd`. On Linux and Windows it is `ctrl-shift`, so that plain `ctrl` keys still reach the terminal.

| Action | macOS | Linux / Windows |
| --- | --- | --- |
| New workspace | `cmd-n` | `ctrl-shift-n` |
| Add repository | `cmd-o` | `ctrl-shift-o` |
| Settings | `cmd-,` | `ctrl-<` (ctrl-shift-,) |
| Toggle sidebar | `cmd-b` | `ctrl-shift-b` |
| Toggle source control | `cmd-g` | `ctrl-shift-g` |
| New terminal tab | `cmd-t` | `ctrl-shift-t` |
| Close tab | `cmd-w` | `ctrl-shift-w` |
| Next / previous tab | `ctrl-tab` / `ctrl-shift-tab` | `ctrl-tab` / `ctrl-shift-tab` |
| Split right | `cmd-d` | `ctrl-shift-d` |
| Split down | `cmd-e` | `ctrl-shift-e` |
| Close pane | `cmd-x` | `ctrl-shift-x` |
| Focus next pane | `cmd-]` | `ctrl-}` (ctrl-shift-]) |
| Copy (terminal) | `cmd-c` | `ctrl-shift-c` |
| Paste (terminal) | `cmd-v` | `ctrl-shift-v` |
| Clear scrollback (terminal) | `cmd-k` | `ctrl-shift-k` |
| Quit | `cmd-q` | `ctrl-shift-q` |

The bindings are defined in `crates/orca-app/src/actions.rs`.

## Architecture

The Cargo workspace has three crates:

- **`orca-core`**: domain logic with no UI.
  - The data model: repos, workspaces, per-workspace metadata, settings.
  - Git, run through the `git` CLI: worktree list/add/remove, status, diff, stage, commit.
  - Workspace path and branch naming.
  - The agent catalog and launch lines.
  - JSON persistence.
- **`orca-terminal`**: PTY sessions (`portable-pty`) wired to an `alacritty_terminal` emulator, plus key encoding and color palettes. It has no GPUI dependency.
- **`orca-app`**: the GPUI binary. Its modules:
  - `state.rs` holds `AppState`, the persisted single source of truth.
  - `root_view.rs` holds the window, the layout, modals and notifications.
  - `sidebar.rs` is the repository and workspace list.
  - `workspace_session.rs` holds tabs and panes per workspace.
  - `terminal_view.rs` is the terminal renderer.
  - `source_control.rs` is the source control panel.
  - `diff_view.rs` is the diff viewer.
  - `modals.rs` holds the dialogs.
  - `theme.rs` holds the design tokens.
  - `actions.rs` holds actions and keybindings.

Git and other blocking IO run on GPUI's background executor, never on the UI thread.

## State file

The app keeps its state in `orca-native-data.json`, in:

- Linux: `~/.config/orca-native/`
- macOS: `~/Library/Application Support/orca-native/`
- Windows: `%APPDATA%\orca-native\`

Set `ORCA_NATIVE_USER_DATA=/some/dir` to use a different directory, for example for an isolated profile or for testing.

On first run, the app imports local repositories from the Electron app's `orca-data.json` if it finds one. That file is never written to.

Logs go to stderr. Set the level with `RUST_LOG`; it defaults to `warn`.

## Vendored `xattr` patch

`gpui 0.2.2` depends on `zed-async-tar`, which depends on `xattr 0.2.3`. That version references `libc::ENOATTR`, which newer `libc` releases no longer export on Linux, so the build fails. `vendor/xattr` is a copy of `xattr 0.2.3` in which `ENOATTR` is defined as `libc::ENODATA` on Linux. The root `Cargo.toml` applies it through `[patch.crates-io]`. Remove the patch once GPUI moves to a fixed `xattr`.

## Roadmap

See [docs/ROADMAP.md](docs/ROADMAP.md) for the remaining Orca capabilities (36 areas, phased by value and effort).
