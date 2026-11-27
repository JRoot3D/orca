# Orca native (GPUI) roadmap

This roadmap lists Orca's remaining capabilities that the native app does not have yet. Three read-only exploration agents mapped them from the Electron codebase (`src/main`, `src/renderer/src`, `src/shared`, `src/cli`). Electron paths are pointers for porting; each area is rebuilt natively rather than translated line by line.

## Already in the native app

- Repos: git repos (every worktree is a workspace) and plain folders. On first run, repos are imported from the Electron app's `orca-data.json`.
- Workspace lifecycle: create a worktree (base ref resolution, branch prefix, unique naming, `~/orca/workspaces/<repo>/<name>`), delete it, pin it, archive it.
- Terminals: PTY plus alacritty_terminal, drawn on the GPU by GPUI, with tabs, resizable splits, selection, copy/paste, bracketed paste, mouse wheel, OSC 52, and terminal query replies.
- Agent launch: starts Orca's agent CLIs (Claude, Codex, OpenCode, ...) in a terminal, optionally with an initial prompt, from the new-workspace dialog or a tab menu.
- Source control: porcelain-v2 status, stage/unstage (per file or all), commit, and a virtualized unified diff view.
- Settings: theme, terminal font, shell, workspace directory and nesting, branch prefix, default agent. Saved atomically to `orca-native-data.json`.

Legend: effort is S (days), M (1–2 weeks), L (weeks), XL (a month or more).

## Phase 1 — Core parity

| Area | Group | Effort | Depends on |
|---|---|---|---|
| Needs-you notifications and attention surfaces | Source control & integrations | S | Agent status detection: OSC 7501 terminal channel |
| Git sync: push/pull/fetch, upstream tracking, rebase onto base, conflict state | Agents & orchestration | M | — |
| orca.yaml setup/teardown hooks and worktree includes | Agents & orchestration | M | — |
| Agent catalog, detection and launch options | Source control & integrations | M | — |
| Agent status detection: OSC 7501 terminal channel | Source control & integrations | M | Agent catalog, detection and launch options |
| File explorer + workspace file watching | Workbench & platform | M | — |
| Code editor pane (text editing, diff, markdown preview) | Workbench & platform | XL | File explorer + workspace file watching |

### Needs-you notifications and attention surfaces

Sends a desktop notification and badge when an agent finishes or blocks on permission/question/auth while the user is away or looking at another pane. Clicking it focuses the right workspace/pane. Has a tray/dock badge and dedup of announced events.

**Native approach:** Use notify-rust (Linux/Windows) and mac-notification-sys or the UNUserNotification API through objc2 (macOS). Track focus with gpui window activation events, and only notify when the pane is not visible or the window is unfocused. Keep an announced-event registry keyed by (pane, turn id) in state.rs. Use the tray-icon crate for the tray/badge, and the gpui dock badge where supported. Clicking a notification sends an action that focuses the workspace and pane.

**Electron reference:** `src/main/notifications/notification-delivery-service.ts`, `src/main/notifications/desktop-notification.ts`, `src/main/notifications/desktop-away-state.ts`, `src/main/notifications/notification-focus-state.ts`, `src/shared/notifications`, `src/shared/bot-notifications.ts`, `src/main/tray`, `src/renderer/src/components/notifications`

### Git sync: push/pull/fetch, upstream tracking, rebase onto base, conflict state

Push (with upstream setup and fork push targets), pull/fetch, ahead/behind counts, rebase onto base branch with autostash, continue/abort, conflict listing and discard. Completes the existing stage/commit panel into a full sync loop.

**Native approach:** Extend orca-core/src/git.rs (currently shells out via run_git) with push/pull/fetch/rebase/discard and `git status --porcelain=v2 --branch` ahead/behind parsing (extend parse_status_v2). Run long ops on gpui background executor with streamed stderr for progress; serialize mutations per-repo with a lock (mirrors git-ref-mutation-state.ts). Keep shelling to git CLI (credential helpers/SSH just work) rather than git2/gix for writes; optionally gix for fast read-only ref/ahead-behind. Add sync buttons + conflict banner to source_control.rs.

**Electron reference:** `/home/user/orca/src/main/git/remotes/remote.ts`, `/home/user/orca/src/main/git/remotes/remote-rebase.ts`, `/home/user/orca/src/main/git/remotes/push-target-validation.ts`, `/home/user/orca/src/main/git/remotes/fork-sync.ts`, `/home/user/orca/src/main/git/source-control/upstream/upstream.ts`, `/home/user/orca/src/main/git/source-control/mutations/rebase-continue.ts`, `/home/user/orca/src/main/git/source-control/mutations/git-conflict-operation.ts`, `/home/user/orca/src/main/git/source-control/mutations/discard-changes.ts`

### orca.yaml setup/teardown hooks and worktree includes

Read orca.yaml (repo) + per-repo settings for setup/archive scripts, run setup in a terminal after worktree creation with ORCA_* env vars, trust prompt for repo-supplied scripts, copy/symlink included untracked files (.env etc.) into new worktrees, and run teardown on removal.

**Native approach:** orca-core hooks module: serde_yaml parse of orca.yaml merged with settings overrides; trust store keyed by script content hash in store.rs; write runner script and launch it as a visible PTY tab via orca-terminal (reuse agent launch path), capturing exit status for a setup-steps indicator. Include-file copying with ignore crate globs.

**Electron reference:** `/home/user/orca/src/main/workspace-hooks/hooks.ts`, `/home/user/orca/src/main/workspace-hooks/effective-hook-config.ts`, `/home/user/orca/src/main/workspace-hooks/create-source-setup-hooks.ts`, `/home/user/orca/src/main/workspace-hooks/created-worktree-setup-trust.ts`, `/home/user/orca/src/main/workspace-hooks/setup-hook-env-vars.ts`, `/home/user/orca/src/main/workspace-hooks/worktree-runner-script.ts`, `/home/user/orca/src/main/git/worktrees/content-paths/worktree-include-file.ts`, `/home/user/orca/src/main/git/worktrees/content-paths/worktree-shared-directories.ts`

### Agent catalog, detection and launch options

A full agent catalog (per-agent launch args, permission/yolo modes, model choice, initial prompt delivery, workspace trust prompts), detection of which CLIs are installed, install/update hints, and 'launch agent into a new worktree' from one picker. GPUI currently has only a static 28-entry id/name/command list.

**Native approach:** Make orca-core/src/agents.rs data-driven: a serde AgentSpec with permission-mode flags, prompt-arg style, model flag and env, loaded from a bundled TOML/JSON generated from tui-agent-config.ts. Detect presence with the `which` crate plus `<cli> --version` run through tokio::process, in parallel with a timeout and the result cached in store.rs. Send the prompt as an argv argument, or write it to the orca-terminal PTY once the agent reports it is ready. Reuse the workspace creation in orca-core/workspaces.rs so 'new worktree + agent' happens in one step, and add a picker modal in orca-app/modals.rs.

**Electron reference:** `src/shared/agent-launch/catalog/tui-agent-config.ts`, `src/shared/agent-launch/catalog/tui-agent-config-types.ts`, `src/shared/agent-launch/choices`, `src/shared/agent-launch/permissions`, `src/shared/agent-launch/picker`, `src/main/agent-launch`, `src/main/agent-launch/preflight`, `src/main/agent-launch/trust`

### Agent status detection: OSC 7501 terminal channel

Agents such as Claude Code, Codex, Grok and pi write their own status (working, blocked on permission/question/auth, done, error) into the terminal stream with OSC 7501. Orca parses it, answers the '?' probe, and shows status dots per pane, tab and workspace. It needs no installation, so it is the cheapest first status source.

**Native approach:** In orca-terminal, hook into the VTE parse path next to alacritty_terminal: a custom OSC dispatcher that catches OSC 7501, parses the key/value payload, and writes the probe reply back to the PTY. Publish a ProgramStatus enum over the existing flume channel to orca-app, keep per-pane status in state.rs, and roll it up into dots in sidebar.rs and the tab bar. Port the state mapping from src/shared/program-status as pure Rust in orca-core with unit tests.

**Electron reference:** `src/shared/program-status`, `src/shared/program-status/agent-status-projector.ts`, `src/shared/program-status/facet.ts`, `src/main/agent-hooks/server/program-status/hook-precedence.ts`, `src/main/agent-hooks/server/program-status/facet-store.ts`, `src/main/agent-hooks/README.md`, `src/shared/agent-status`, `src/shared/agent-dot-state.ts`

### File explorer + workspace file watching

Right-sidebar tree of the active worktree/folder with lazy expand, selection, create/rename/delete/move mutations, drag-drop, and live updates from filesystem watching.

**Native approach:** New orca-fs crate: `ignore` crate (gitignore-aware walking), `notify` + `notify-debouncer-full` for watching on a background thread, events sent to the UI over flume (the existing pattern). Use `trash` for deletes and write files atomically via tempfile+rename (matches durable-file-write.ts). GPUI: virtualized `uniform_list` tree in a right-sidebar dock next to the existing source_control.rs panel, with git status decorations taken from orca-core/git.rs. Keep the FS layer behind a trait so SSH/WSL backends can plug in later.

**Electron reference:** `/home/user/orca/src/renderer/src/components/right-sidebar/file-explorer`, `/home/user/orca/src/renderer/src/store/slices/editor/explorer`, `/home/user/orca/src/main/filesystem`, `/home/user/orca/src/renderer/src/components/file-actions`

### Code editor pane (text editing, diff, markdown preview)

Monaco-based file editor tabs with syntax highlighting, find, save/autosave, external-change reload and conflict review, plus markdown/CSV/PDF/image viewers, blame, and open-in-external-editor.

**Native approach:** Start from gpui-component's Input/code editor (rope + tree-sitter highlighting) rather than porting Zed's editor. Buffers use `ropey`, highlighting uses `tree-sitter` plus language grammars, and the find widget is built on `regex`/`grep-searcher`. Editor tabs live in the existing tab/split layout next to terminal tabs (state.rs/root_view.rs). Reuse diff_view.rs for side-by-side diffs. Get external-change detection from the orca-fs watcher. Use `pulldown-cmark` for markdown preview. Phase 1: view and edit plain text; phase 2: LSP-free niceties; leave out notebooks and rich markdown.

**Electron reference:** `/home/user/orca/src/renderer/src/components/editor`, `/home/user/orca/src/renderer/src/components/editor/monaco`, `/home/user/orca/src/renderer/src/components/editor/autosave`, `/home/user/orca/src/renderer/src/components/editor/external-changes`, `/home/user/orca/src/renderer/src/components/editor/markdown-preview`, `/home/user/orca/src/renderer/src/store/slices/editor/buffers`, `/home/user/orca/src/main/editor/format-editor-text.ts`, `/home/user/orca/src/main/external-editors`

## Phase 2 — High value

| Area | Group | Effort | Depends on |
|---|---|---|---|
| Notes / review comments | Workbench & platform | S | Code editor pane (text editing, diff, markdown preview) |
| Branches: picker, switch, create, rename, base ref selection | Agents & orchestration | M | Git sync: push/pull/fetch, upstream tracking, rebase onto base, conflict state |
| Diff comments and review notes delivered to agents | Agents & orchestration | M | Branch/commit comparisons, history, blame, combined diff view |
| Worktree lifecycle: rename/move, archive & safe removal, cleanup | Agents & orchestration | M | orca.yaml setup/teardown hooks and worktree includes |
| Agent session resume and conversation history | Source control & integrations | M | Managed agent hooks and the loopback hook server, Agent catalog, detection and launch options |
| Workspace text search + quick-open | Workbench & platform | M | File explorer + workspace file watching, Code editor pane (text editing, diff, markdown preview) |
| Command palette (cmd-j) + keybindings | Workbench & platform | M | — |
| Orca CLI + local runtime RPC | Workbench & platform | M | — |
| Branch/commit comparisons, history, blame, combined diff view | Agents & orchestration | L | Branches: picker, switch, create, rename, base ref selection |
| Issue trackers & work-item linking (GitHub/GitLab issues, Linear, Jira) | Agents & orchestration | L | Forge abstraction + hosted review (PR/MR) creation, status, checks |
| Managed agent hooks and the loopback hook server | Source control & integrations | L | Agent status detection: OSC 7501 terminal channel |
| Forge abstraction + hosted review (PR/MR) creation, status, checks | Agents & orchestration | XL | Git sync: push/pull/fetch, upstream tracking, rebase onto base, conflict state |
| Native chat UI over ACP and structured sessions | Source control & integrations | XL | Agent catalog, detection and launch options, Managed agent hooks and the loopback hook server |
| Orchestration crews (coordinator and worker agents) | Source control & integrations | XL | Managed agent hooks and the loopback hook server, Agent catalog, detection and launch options, Needs-you notifications and attention surfaces |
| Remote hosts: SSH | Workbench & platform | XL | File explorer + workspace file watching |

### Notes / review comments

Users attach notes or comments to diff lines and files in a worktree, collect them on a notes shelf in source control, and send them as a prompt to the agent running in that workspace's terminal.

**Native approach:** Store notes per worktree in orca-core/store.rs as serde JSON (anchored by file path, line range and content hash). Add gutter affordances in diff_view.rs and the editor, plus a shelf section in source_control.rs. Delivery formats the notes into text and writes it to the agent PTY through the existing orca-terminal session input API.

**Electron reference:** `/home/user/orca/src/renderer/src/components/right-sidebar/source-control/notes`, `/home/user/orca/src/renderer/src/components/notes/delivery`, `/home/user/orca/src/renderer/src/components/editor/review-note-delivery`, `/home/user/orca/src/renderer/src/components/diff-comments`

### Branches: picker, switch, create, rename, base ref selection

Fuzzy branch picker (local + remote), switch/create/rename branch in a worktree, detached-HEAD badge, and per-workspace base ref picker with pre-fetch of the base before worktree creation.

**Native approach:** orca-core: list refs via `git for-each-ref --format` (or gix ref iteration), switch/rename via git CLI; persist base_ref per workspace in model.rs/store.rs (default_base_ref already exists). UI: reusable fuzzy picker component in orca-app (nucleo crate for matching) shared with other pickers.

**Electron reference:** `/home/user/orca/src/main/git/worktrees/checkout/branch-switch.ts`, `/home/user/orca/src/main/git/worktrees/checkout/branch-rename.ts`, `/home/user/orca/src/main/git/worktrees/checkout/create-branch.ts`, `/home/user/orca/src/main/git/worktrees/creation/worktree-base-ref-probe.ts`, `/home/user/orca/src/main/git/worktrees/creation/worktree-base-refresh.ts`, `/home/user/orca/src/main/workspaces/creation/worktree-create-base.ts`, `/home/user/orca/src/main/git/remotes/compare-base-ref-fetch.ts`, `/home/user/orca/src/renderer/src/components/right-sidebar/source-control/branches/BranchPicker.tsx`

### Diff comments and review notes delivered to agents

Users select line ranges in a diff and attach comments; comments persist per workspace and can be formatted and sent to the running agent terminal as a review prompt.

**Native approach:** orca-core: DiffComment model (file, side, line range, body, anchor oid) serialized with serde into existing store.rs per-workspace state; formatter port of diff-comments-format.ts. orca-app: gutter click/drag range selection in diff_view, inline card element, 'send to agent' writes formatted text into the workspace's PTY via orca-terminal session input.

**Electron reference:** `/home/user/orca/src/shared/file-review/diff-comment-types.ts`, `/home/user/orca/src/shared/file-review/diff-comment-schema.ts`, `/home/user/orca/src/shared/file-review/diff-comments-format.ts`, `/home/user/orca/src/shared/file-review/diff-comment-mutation.ts`, `/home/user/orca/src/main/workspaces/catalog/folder-workspace-diff-comments.ts`, `/home/user/orca/src/renderer/src/components/diff-comments`, `/home/user/orca/src/renderer/src/components/editor/review-note-delivery`, `/home/user/orca/src/renderer/src/components/right-sidebar/source-control/review`

### Worktree lifecycle: rename/move, archive & safe removal, cleanup

Rename workspace (display name, branch, optionally `git worktree move`), archive/delete with preflight warning about unpushed commits and untracked files, optional branch deletion, background removal, and a cleanup dialog suggesting stale/merged workspaces.

**Native approach:** orca-core workspaces.rs: extend delete_worktree with preflight (status + `git log @{u}..` / base..HEAD + untracked list), branch delete, archive hook run; move via `git worktree move`; background removal thread with rename-to-trash then remove_dir_all for speed. Archived flag in model.rs; cleanup scan uses forge merged-state when available.

**Electron reference:** `/home/user/orca/src/main/git/worktrees/movement/worktree-move.ts`, `/home/user/orca/src/main/git/worktrees/removal/worktree-removal.ts`, `/home/user/orca/src/main/git/worktrees/removal/worktree-removal-preflight.ts`, `/home/user/orca/src/main/git/worktrees/removal/worktree-at-risk-local-files.ts`, `/home/user/orca/src/main/git/worktrees/removal/worktree-branch-removal.ts`, `/home/user/orca/src/main/workspaces/removal/worktree-background-removal.ts`, `/home/user/orca/src/main/workspaces/removal/worktree-archive-hook-gate.ts`, `/home/user/orca/src/main/workspaces/cleanup/workspace-cleanup-runner.ts`

### Agent session resume and conversation history

Records each pane's provider session id so agents come back (claude --resume, codex resume) after an app restart. Includes search and browse of past conversations per workspace, and auto-naming of sessions.

**Native approach:** Persist the pane-to-provider-session mapping (from hooks or transcript discovery) in orca-core store.rs next to the existing tab persistence. On restore, relaunch with the per-agent resume flag from the catalog. Index transcripts with walkdir + serde_json, and use tantivy or rusqlite FTS5 for search. Generate names with a headless agent call or the first prompt.

**Electron reference:** `src/main/native-chat/transcript-discovery`, `src/main/native-chat/transcript-reader.ts`, `src/main/native-chat/conversation-naming`, `src/main/agent-hooks/server/launch-resume-identity-event.ts`, `src/main/agent-hooks/identity/sleeping-agent-records.ts`, `src/renderer/src/components/agent-session-continuation`, `src/renderer/src/components/session-search`

### Workspace text search + quick-open

Project-wide content search with include/exclude filters and click-to-open-at-line (the Electron app runs bundled ripgrep), plus fuzzy file-name matching.

**Native approach:** Run search in-process with ripgrep's library crates (`grep-searcher`, `grep-regex`, `ignore` WalkParallel) on a background executor, streaming results over flume and cancelling with an AtomicBool; no bundled rg binary is needed locally. For remote hosts, shell out to `rg --json` over the exec channel. Use `nucleo` for fuzzy file and palette matching.

**Electron reference:** `/home/user/orca/src/renderer/src/components/right-sidebar/file-explorer/content-search`, `/home/user/orca/src/main/ripgrep`, `/home/user/orca/src/renderer/src/components/editor/monaco/monaco-codebase-search.ts`, `/home/user/orca/src/shared/palette-match`

### Command palette (cmd-j) + keybindings

Cmd-J palette that searches workspaces, projects, sessions and tasks and runs quick actions, with filter chips and host badges. A keybinding file lets users rebind shortcuts.

**Native approach:** A GPUI modal (same pattern as the settings modal in modals.rs) with a `nucleo` matcher over sources gathered from orca-core (repos, worktrees, terminal tabs, actions.rs actions). Map GPUI `actions!` and KeyBinding contexts to a user keymap JSON file parsed with serde in orca-core/settings.rs. Result sources are a trait so file, search and browser entries can be added later.

**Electron reference:** `/home/user/orca/src/renderer/src/components/cmd-j`, `/home/user/orca/src/main/keybindings`, `/home/user/orca/src/shared/keybindings`, `/home/user/orca/src/renderer/src/components/worktree-jump`

### Orca CLI + local runtime RPC

The `orca` command lets users and agents control the app from a terminal: launch or attach to the app, list and create workspaces, open files at a line, drive terminals and the browser, and manage hosts. It talks to the running app over a local RPC socket.

**Native approach:** Add an orca-cli binary crate using `clap`, and put the JSON-RPC server in orca-app on a Unix socket or Windows named pipe with `interprocess` + `serde_json` (line-delimited, matching src/main/jsonl-rpc). Method handlers call orca-core directly, and the socket path goes in the dirs config dir. Inject ORCA_* env vars into agent PTYs in orca-terminal so agents can find the socket. Start with the workspace, terminal and file-open groups.

**Electron reference:** `/home/user/orca/src/cli`, `/home/user/orca/src/cli/runtime`, `/home/user/orca/src/cli/workspaces`, `/home/user/orca/src/cli/terminals`, `/home/user/orca/src/cli/files`, `/home/user/orca/src/main/runtime/rpc`, `/home/user/orca/src/main/cli`

### Branch/commit comparisons, history, blame, combined diff view

Change scope selector (working tree vs. branch-vs-base vs. single commit), multi-file combined diff, commit history/graph and inline blame.

**Native approach:** orca-core: `git diff --merge-base base...HEAD --name-status/-p`, `git log --format` parsing, `git blame --porcelain`; LRU cache keyed by oid pair (lru crate). orca-app: upgrade diff_view.rs (24 lines now) to a virtualized uniform_list of hunks with side-by-side option, syntax highlight via tree-sitter or syntect; simple lane-based graph renderer for history.

**Electron reference:** `/home/user/orca/src/main/git/source-control/comparisons/branch-compare.ts`, `/home/user/orca/src/main/git/source-control/comparisons/branch-diff.ts`, `/home/user/orca/src/main/git/source-control/comparisons/commit-diff.ts`, `/home/user/orca/src/main/git/source-control/history.ts`, `/home/user/orca/src/main/git/source-control/blame/git-blame-read.ts`, `/home/user/orca/src/main/git/source-control/diffs/file-diff.ts`, `/home/user/orca/src/renderer/src/components/editor/combined-diff`, `/home/user/orca/src/renderer/src/components/editor/git-graph`

### Issue trackers & work-item linking (GitHub/GitLab issues, Linear, Jira)

Browse/search issues from GitHub, GitLab, Linear, Jira; create a workspace from an issue (branch name + issue context passed to the agent); link issue to workspace and PR; show issue title/state in sidebar.

**Native approach:** orca-forge gains `trait IssueSource { search, get, comment }`; GitHub/GitLab via gh/glab; Linear via GraphQL over reqwest (graphql_client or hand-written queries) with API key in keyring; Jira REST + ADF->markdown converter later. Workspace model gets `linked_issue` field; task list view in orca-app; issue body written to a context file passed to agent launch (agents.rs).

**Electron reference:** `/home/user/orca/src/main/github/issues`, `/home/user/orca/src/main/github/workspace-links`, `/home/user/orca/src/main/gitlab/issues`, `/home/user/orca/src/main/linear/issues`, `/home/user/orca/src/main/linear/accounts`, `/home/user/orca/src/main/jira/client.ts`, `/home/user/orca/src/main/source-control/pull-request-linked-issue.ts`, `/home/user/orca/src/main/workspace-hooks/issue-command-file.ts`

### Managed agent hooks and the loopback hook server

Orca installs per-agent hooks/plugins (Claude settings.json hooks, Codex hooks, OpenCode/pi plugins) that POST to a loopback server. They report the prompt, tool use, assistant reply, provider session id (for resume), model and subagents. Hooks take precedence over OSC 7501. The same events also drive the first-work branch/workspace auto-rename.

**Native approach:** Run an axum (or tiny_http) server on 127.0.0.1 with a random port and a per-launch token, inside the app's tokio runtime. Pass ORCA_HOOK_PORT/TOKEN and the pane id as env vars through portable-pty. Hook scripts stay small shell/curl scripts written to the app data dir, and the installers that edit JSON configs (~/.claude/settings.json, etc.) use serde_json with file locks (fs4). Normalize payloads into the same ProgramStatus/AgentEvent types as the OSC area, with the precedence rule (hooks win, OSC fills in after 2 minutes of hook silence). Persist the last status and session ids in orca-core store.rs so agents can be resumed.

**Electron reference:** `src/main/agent-hooks/server/agent-hook-server.ts`, `src/main/agent-hooks/server`, `src/main/agent-hooks/installation/managed-agent-hook-registry.ts`, `src/main/agent-hooks/installation/scripts`, `src/main/agent-hooks/identity`, `src/main/agent-hooks/observations/agent-transition-detector.ts`, `src/main/agent-hooks/first-work`, `src/shared/agent-hook-listener`

### Forge abstraction + hosted review (PR/MR) creation, status, checks

Detect forge from remote URL, show the PR/MR linked to the current branch with CI check status, create PRs (templates, draft, stacked), refresh on a paced schedule. GitHub and GitLab first; Bitbucket/Gitea/Azure DevOps share the same trait.

**Native approach:** New crate orca-forge: `trait Forge { lookup_review_for_branch, create_review, list_checks, ... }`, remote URL parser for host detection. GitHub/GitLab via spawning `gh api`/`glab api` (matches Electron's hosted-cli approach, reuses user auth) with serde_json; Bitbucket/Gitea/ADO via reqwest + tokens in keyring crate. Background refresh task with backoff per workspace; results cached in store. Checks panel as a right-sidebar view in orca-app.

**Electron reference:** `/home/user/orca/src/main/source-control/forge-provider.ts`, `/home/user/orca/src/main/source-control/forge-provider-detection.ts`, `/home/user/orca/src/main/source-control/hosted-review.ts`, `/home/user/orca/src/main/source-control/hosted-review-creation.ts`, `/home/user/orca/src/main/source-control/pull-request-template.ts`, `/home/user/orca/src/main/source-control/stacked-hosted-review-creation.ts`, `/home/user/orca/src/main/github/client`, `/home/user/orca/src/main/github/pull-requests/refresh/pr-refresh-coordinator.ts`

### Native chat UI over ACP and structured sessions

An alternative to the raw terminal: agents run as Agent Client Protocol (JSON-RPC over stdio) subprocesses, or their transcripts are tailed, and they render as a chat with streamed messages, tool-call cards, permission prompts, model picker, attachments, history and resume. Per-agent dialects handle protocol quirks.

**Native approach:** Use the official `agent-client-protocol` Rust crate (from Zed) for the JSON-RPC peer, or tokio + serde_json line-delimited RPC. Spawn agents with tokio::process (claude-code-acp, codex acp, gemini --experimental-acp, etc.) and give each session an actor task with mpsc to the UI. Zed's agent_ui/acp_thread is a direct GPUI reference for thread and tool-call rendering. Store transcripts as JSONL in the app data dir, and render markdown with gpui-component's markdown/text views. Dialect quirks become a trait with per-agent impls.

**Electron reference:** `src/main/acp/transport/acp-json-rpc-peer.ts`, `src/main/acp/process/acp-agent-connection.ts`, `src/main/acp/session`, `src/main/acp/launch`, `src/main/acp/acp-dialects`, `src/main/acp/registry/acp-registry-catalog.ts`, `src/main/acp/discovery`, `src/main/acp/history`

### Orchestration crews (coordinator and worker agents)

A coordinator agent splits work into tasks, starts worker agents in their own worktrees, and exchanges messages with them through a mailbox, with approvals, a task dock and a fleet view. Agents call back into Orca through the `orca` CLI/RPC.

**Native approach:** Build a coordinator in a new orca-orchestration crate: tasks, mailbox and approvals stored in rusqlite, and a local RPC endpoint (axum on loopback or a Unix socket via interprocess) that agents reach through a small Rust `orca` CLI binary (clap) exposed on PATH in the PTY env. Workers are ordinary worktree workspaces plus agent launches reusing orca-core. Messages are delivered to each worker by writing to its PTY or, for structured sessions, to its ACP session. Add a crew panel/dock view in orca-app.

**Electron reference:** `src/main/runtime/orchestration/coordinator`, `src/main/runtime/orchestration/crew`, `src/main/runtime/orchestration/mailbox`, `src/main/runtime/orchestration/workers`, `src/main/runtime/orchestration/turn-delivery`, `src/main/runtime/orchestration/dock`, `src/main/runtime/orchestration/db`, `src/shared/orchestration`

### Remote hosts: SSH

Users add SSH hosts (from ssh_config, password/key/agent auth, host-key verification), browse remote dirs, open remote repos and worktrees, and run agent terminals remotely. Includes reconnect, port forwarding, and an optional managed Orca server on the host.

**Native approach:** Phase A: shell out to system `ssh` with ControlMaster multiplexing (the Electron app also has a system-transport path in src/main/ssh/system-transport). Run remote PTYs as `ssh -tt host cmd` inside the existing portable-pty sessions in orca-terminal, so the terminal UI is reused unchanged. Phase B: use `russh` + `russh-keys` for native auth, channels and `-L` forwards. Parse config with `ssh2-config`. Add a HostBackend trait in orca-core (exec, fs read/list/write, git via remote exec) that the local backend implements as well. Port forwarding runs as tokio tasks.

**Electron reference:** `/home/user/orca/src/main/ssh`, `/home/user/orca/src/main/ssh/connection`, `/home/user/orca/src/main/ssh/port-forwarding`, `/home/user/orca/src/main/ssh/host-server`, `/home/user/orca/src/main/ssh/host-keys`, `/home/user/orca/src/main/host`, `/home/user/orca/src/renderer/src/components/ssh-host-form`, `/home/user/orca/src/renderer/src/components/host-picker`

## Phase 3 — Breadth

| Area | Group | Effort | Depends on |
|---|---|---|---|
| Integrations settings: credentials & account connection | Agents & orchestration | S | — |
| Open in external editor / file manager | Agents & orchestration | S | — |
| Onboarding flow | Workbench & platform | S | Command palette (cmd-j) + keybindings |
| AI commit message and source-control agent actions | Agents & orchestration | M | Git sync: push/pull/fetch, upstream tracking, rebase onto base, conflict state, Forge abstraction + hosted review (PR/MR) creation, status, checks |
| Agent accounts and sign-in profiles | Source control & integrations | M | Agent catalog, detection and launch options |
| Usage, cost and rate-limit tracking | Source control & integrations | M | Agent accounts and sign-in profiles |
| Automations (scheduled and event-triggered agent runs) | Source control & integrations | L | Agent catalog, detection and launch options, Managed agent hooks and the loopback hook server, Needs-you notifications and attention surfaces |
| WSL + ephemeral VMs / environment providers | Workbench & platform | L | Remote hosts: SSH |
| Auto-update, crash reporting, telemetry | Workbench & platform | L | — |
| Pull request page: conversation, files, review comments, merge | Agents & orchestration | XL | Forge abstraction + hosted review (PR/MR) creation, status, checks, Diff comments and review notes delivered to agents |
| Browser pane | Workbench & platform | XL | Orca CLI + local runtime RPC |

### Integrations settings: credentials & account connection

Settings pane listing each forge/tracker with connection status: detects gh/glab CLI auth, accepts API tokens for Bitbucket/Gitea/ADO/Linear/Jira, stores them securely.

**Native approach:** keyring crate (macOS Keychain, Secret Service, Windows Credential Manager) behind an orca-core credentials module; `gh auth status`/`glab auth status` probes; new Integrations tab in existing settings modal.

**Electron reference:** `/home/user/orca/src/renderer/src/components/integrations/source-control`, `/home/user/orca/src/main/bitbucket/credential-store.ts`, `/home/user/orca/src/main/bitbucket/resolve-auth.ts`, `/home/user/orca/src/main/github/accounts/auth-diagnose.ts`, `/home/user/orca/src/main/github/accounts/gh-capability-state.ts`, `/home/user/orca/src/main/linear/accounts/linear-token-store.ts`, `/home/user/orca/src/main/jira/site-credential-store.ts`, `/home/user/orca/src/main/credentials`

### Open in external editor / file manager

Open a workspace or file (at line) in VS Code, Cursor, Zed, JetBrains IDEs, etc., or reveal in Finder/Explorer; user picks a default editor in settings.

**Native approach:** orca-core editors module: table of known editors with CLI names and probe paths (which crate), spawn detached via std::process::Command; `open`/`xdg-open`/`explorer` via the open crate for reveal. Settings field for preferred editor; context-menu actions on sidebar workspaces and changed files.

**Electron reference:** `/home/user/orca/src/main/external-editors/external-editor-launch.ts`, `/home/user/orca/src/main/external-editors/open-in-editor-command.ts`, `/home/user/orca/src/main/external-editors/vscode-cli-install-paths.ts`, `/home/user/orca/src/main/external-editors/jetbrains-windows-gui-launchers.ts`, `/home/user/orca/src/main/external-editors/remote-ssh-editor-launch.ts`, `/home/user/orca/src/main/external-editors/default-app-location-open.ts`

### Onboarding flow

First-run wizard covering language, theme, agent pick and install check, notification permission, integrations and a Windows terminal step, plus an environment doctor that detects missing tools.

**Native approach:** A multi-step GPUI modal reusing settings modal components (modals.rs) and theme.rs. Agent detection reuses orca-core/agents.rs (which/PATH probing). The inline install terminal embeds an orca-terminal session. Store completion state in orca-core settings.

**Electron reference:** `/home/user/orca/src/renderer/src/components/onboarding`, `/home/user/orca/src/shared/onboarding`, `/home/user/orca/src/renderer/src/components/setup-guide`, `/home/user/orca/src/main/environment-doctor`

### AI commit message and source-control agent actions

Generate commit messages from the staged diff, and one-click agent actions (resolve conflicts, fix failing checks, address review) that launch an agent with a prepared prompt.

**Native approach:** Pipe staged diff into a configured agent CLI in non-interactive mode (e.g. `claude -p`) as a subprocess and fill the commit box; agent actions reuse agents.rs launch into a new PTY tab with a templated prompt built from conflict list / check failures / diff comments.

**Electron reference:** `/home/user/orca/src/renderer/src/components/right-sidebar/source-control/commit/use-commit-message-generation.ts`, `/home/user/orca/src/renderer/src/components/right-sidebar/source-control/ai/SourceControlAgentActionDialog.tsx`, `/home/user/orca/src/renderer/src/components/right-sidebar/source-control/ai/use-conflict-recovery-composer.ts`, `/home/user/orca/src/main/text-generation`

### Agent accounts and sign-in profiles

Lets the user manage several Claude/Codex/Cursor/Grok accounts and choose which one a launched agent uses. Each account gets an isolated managed home or config directory plus credentials in the OS keychain, with switching and sign-in flows.

**Native approach:** Use the keyring crate for secrets (macOS Keychain, Secret Service, Windows Credential Manager). Each account gets a managed directory under the app data dir, and launch injects CLAUDE_CONFIG_DIR / CODEX_HOME, etc., into the portable-pty env. Run sign-in by starting the CLI's own login command in a terminal tab. Add an accounts section to the existing settings modal.

**Electron reference:** `src/main/claude-accounts`, `src/main/claude-accounts/runtime-auth-service.ts`, `src/main/codex-accounts`, `src/main/codex-accounts/managed-homes`, `src/main/cursor-accounts`, `src/main/grok-accounts`, `src/shared/agent-accounts`, `src/main/macos-keychain`

### Usage, cost and rate-limit tracking

Scans the Claude (~/.claude/projects/*.jsonl) and Codex (rollout files) transcripts to count tokens and estimate cost per model, session, worktree and automation, with incremental caching. Shows rate-limit buckets per account in a stats page and the status bar.

**Native approach:** Write a background scanner in a new orca-usage crate: walkdir + notify for file changes, and serde_json streaming line parse with byte-offset checkpoints for incremental reads. Aggregate in rusqlite (bundled), with a pricing table as static data. Attribute usage to worktrees by matching the transcript cwd against orca-core workspace paths. The UI is a stats view with simple bar charts drawn with gpui primitives, plus a status-bar summary.

**Electron reference:** `src/main/claude-usage/scanner.ts`, `src/main/claude-usage/transcript-record-parser.ts`, `src/main/claude-usage/claude-model-pricing.ts`, `src/main/claude-usage/worktree-attribution.ts`, `src/main/codex-usage/scanner.ts`, `src/main/codex-usage/codex-rollout-file-parse.ts`, `src/main/opencode-usage`, `src/main/muse-usage`

### Automations (scheduled and event-triggered agent runs)

Users define prompts that run an agent on a cron schedule or on events (PR checks, webhooks), optionally in a fresh worktree. Orca keeps run history and captured output, handles wake/sleep catch-up, and has prechecks.

**Native approach:** Run a scheduler task on tokio using the cron crate (or croner) to compute due runs, with missed-run catch-up after resume. Store definitions and run history in rusqlite. Launch runs through the same agent-launch path, headless (claude -p / codex exec via tokio::process) or as a terminal tab. Poll GitHub PR checks with octocrab. Add an automations page with an editor modal.

**Electron reference:** `src/main/automations/automation-service.ts`, `src/main/automations/automation-due-runs.ts`, `src/main/automations/automation-trigger-runs.ts`, `src/main/automations/dispatch`, `src/main/automations/launch`, `src/main/automations/run-history`, `src/main/automations/external-managers`, `src/main/webhooks`

### WSL + ephemeral VMs / environment providers

Windows users can run workspaces inside WSL distros. Recipe-driven environment providers run shell recipes to provision, suspend, resume and clean up ephemeral VMs, which are then reached over SSH.

**Native approach:** WSL: a HostBackend impl that spawns through `wsl.exe -d <distro> --exec`, translates paths between \\wsl$ and Linux, and finds distros with `wsl -l -v`; behind cfg(windows). Ephemeral VMs: model the shell-recipe driver as a provider trait in a new orca-hosts crate that runs recipe scripts with tokio::process and persists provisioning state in store.rs. A provisioned VM becomes an SSH host, so it reuses the SSH backend.

**Electron reference:** `/home/user/orca/src/main/wsl`, `/home/user/orca/src/main/ephemeral-vm`, `/home/user/orca/src/main/environment-providers`, `/home/user/orca/src/renderer/src/components/settings/wsl`, `/home/user/orca/src/renderer/src/components/settings/virtual-machines`, `/home/user/orca/src/renderer/src/components/settings/runtime-environments`, `/home/user/orca/src/cli/hosts/vm.ts`

### Auto-update, crash reporting, telemetry

Covers three areas. Updates: background checks, download, install on restart, and nudges, with a Linux package path. Crash reporting: crashpad minidumps, breadcrumbs, and a crash report dialog with a diagnostic bundle. Telemetry: PostHog events that require opt-in or opt-out consent, with sampling.

**Native approach:** Updates: use `self_update` or a custom checker against the same releases feed (reqwest + semver), with platform installers (Sparkle-style replace on macOS, MSI/NSIS on Windows, AppImage swap on Linux). Crashes: `sentry` crate with a panic hook, or `crash-handler` + `minidumper` running out-of-process, plus a breadcrumb ring buffer persisted to disk. Telemetry: a thin PostHog HTTP client (reqwest, batched queue on a background task) gated by a consent flag in orca-core settings, reusing the install-id format.

**Electron reference:** `/home/user/orca/src/main/updater`, `/home/user/orca/src/renderer/src/components/settings/updates`, `/home/user/orca/src/main/crash-reporting`, `/home/user/orca/src/renderer/src/components/crash-report`, `/home/user/orca/src/main/telemetry`, `/home/user/orca/src/shared/telemetry`, `/home/user/orca/src/renderer/src/components/settings/privacy`

### Pull request page: conversation, files, review comments, merge

Full in-app PR/MR page: description, timeline comments, file diffs with review threads, reviewers/assignees, approve/request changes, merge with strategy, conflict summary.

**Native approach:** Build on orca-forge trait with read/mutate methods; markdown rendering via pulldown-cmark into gpui elements (or gpui markdown support); reuse diff_view + diff comment cards for review threads. Image upload deferred.

**Electron reference:** `/home/user/orca/src/renderer/src/components/pull-request-page`, `/home/user/orca/src/main/github/pull-requests/files/pull-request-file-data.ts`, `/home/user/orca/src/main/github/pull-requests/files/pr-review-comment-lines.ts`, `/home/user/orca/src/main/github/pull-requests/conflicts/conflict-summary.ts`, `/home/user/orca/src/main/github/client/merge`, `/home/user/orca/src/main/github/comments/comment-reactions.ts`, `/home/user/orca/src/main/gitlab/merge-requests/mr-discussion-notes.ts`, `/home/user/orca/src/main/gitlab/merge-requests/merge-request-review-mutations.ts`

### Browser pane

An embedded browser tab per workspace for previewing dev servers. It has history, downloads, cookies/profiles and devtools, and agents can drive it through CDP from the orca CLI (navigate, click, screenshot, element grab).

**Native approach:** GPUI has no webview, so there are two options. (1) Embed `wry` as a child native window positioned over a GPUI placeholder element (WebView2 on Windows, WKWebView on macOS, WebKitGTK on Linux); this gives basic preview but no CDP on WebKit. (2) Launch a managed headless or windowed Chromium with `chromiumoxide` for agent automation over CDP, and stream screenshots into a GPUI image element. Recommendation: ship 'open in system browser' plus CDP-driven external Chromium first, and defer an embedded webview.

**Electron reference:** `/home/user/orca/src/renderer/src/components/browser-pane`, `/home/user/orca/src/main/browser`, `/home/user/orca/src/main/browser/cdp`, `/home/user/orca/src/main/browser/sessions`, `/home/user/orca/src/cli/browser`, `/home/user/orca/src/renderer/src/store/slices/browser`

## Phase 4 — Long tail

| Area | Group | Effort | Depends on |
|---|---|---|---|
| Sparse checkout worktrees and presets | Agents & orchestration | S | Branches: picker, switch, create, rename, base ref selection |
| Mobile app pairing + relay | Workbench & platform | L | Orca CLI + local runtime RPC |
| Bots (Slack, Linear, GitHub connectors) | Source control & integrations | XL | Automations (scheduled and event-triggered agent runs), Native chat UI over ACP and structured sessions, Agent accounts and sign-in profiles |

### Sparse checkout worktrees and presets

Create worktrees with cone-mode sparse checkout of selected directories, saved per-repo presets, and show sparse state for existing worktrees.

**Native approach:** orca-core: `git worktree add --no-checkout` then `git sparse-checkout set --cone <dirs>` and `git checkout`; presets in repo settings; directory picker reuses `git ls-tree -d` listing. Option in the existing create-worktree modal.

**Electron reference:** `/home/user/orca/src/main/git/worktrees/creation/worktree-sparse-add.ts`, `/home/user/orca/src/main/git/worktrees/sparse-checkout/worktree-sparse-state.ts`, `/home/user/orca/src/main/git/worktrees/sparse-checkout/worktree-sparse-checkout-cache.ts`, `/home/user/orca/src/renderer/src/components/sparse/SparsePresetChooser.tsx`, `/home/user/orca/src/renderer/src/components/sparse/SparseDirectoryPicker.tsx`

### Mobile app pairing + relay

The desktop app shows a QR pairing offer (LAN address or cloud relay) so the Orca phone app can see workspaces and terminals and send prompts, with a list of paired devices and revocation.

**Native approach:** Reuse the RPC method layer from the CLI work, exposed over a WebSocket server (`tokio-tungstenite`, TLS via `rustls`/`rcgen`) on a chosen network interface (`if-addrs`). Generate the QR code with the `qrcode` crate and render it as a GPUI image. Keep the mobile-bridge frame protocol wire-compatible so the existing phone app keeps working. Cloud relay comes later.

**Electron reference:** `/home/user/orca/src/renderer/src/components/mobile`, `/home/user/orca/src/main/runtime/mobile-desktop-relay`, `/home/user/orca/src/main/runtime/mobile-cloud-relay`, `/home/user/orca/src/shared/mobile-bridge`, `/home/user/orca/src/main/server`, `/home/user/orca/src/cli/runtime/pairing`

### Bots (Slack, Linear, GitHub connectors)

Bots that people can message from Slack, Linear or GitHub. Requests arrive through Orca's cloud connector relay, run as background agent sessions on the desktop, and answers are posted back. Bots have memory, access control, attribution and avatars. This is the largest UI surface (about 700 renderer files).

**Native approach:** Defer to a late phase. Write a connector client in reqwest + tokio-tungstenite against the existing cloud relay API (the protocol is defined in connector-cloud), so the Electron backend contract can be reused rather than calling Slack/Linear directly. Bot runs reuse the automation run path and ACP structured sessions, and state goes in rusqlite. Use octocrab for GitHub, and graphql_client + reqwest for Linear.

**Electron reference:** `src/main/bots`, `src/main/bots/bot-chat-session.ts`, `src/main/bots/bot-background-run.ts`, `src/main/connector-cloud/connector-cloud.ts`, `src/main/connector-cloud/bots-cloud-client.ts`, `src/main/connector-cloud/connector-deliveries.ts`, `src/main/automations/bot-automation-launch.ts`, `src/main/linear`
