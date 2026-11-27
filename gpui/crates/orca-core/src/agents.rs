use serde::{Deserialize, Serialize};

/// A terminal (TUI) coding agent Orca can launch in a workspace terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    /// Command line typed into the shell to start the agent.
    pub launch_cmd: &'static str,
}

const fn agent(id: &'static str, display_name: &'static str, launch_cmd: &'static str) -> AgentSpec {
    AgentSpec { id, display_name, launch_cmd }
}

/// Mirrors `src/shared/agent-launch/catalog/tui-agent-config.ts` in the Electron app.
pub const AGENTS: &[AgentSpec] = &[
    agent("claude", "Claude", "claude"),
    agent("codex", "Codex", "codex"),
    agent("opencode", "OpenCode", "opencode"),
    agent("aider", "Aider", "aider"),
    agent("goose", "Goose", "goose"),
    agent("amp", "Amp", "amp"),
    agent("cursor", "Cursor", "cursor-agent"),
    agent("copilot", "GitHub Copilot", "copilot"),
    agent("droid", "Droid", "droid"),
    agent("kimi", "Kimi", "kimi"),
    agent("qwen-code", "Qwen Code", "qwen"),
    agent("cline", "Cline", "cline"),
    agent("kilo", "Kilocode", "kilo"),
    agent("kiro", "Kiro", "kiro-cli chat --tui"),
    agent("crush", "Charm", "crush"),
    agent("aug", "Auggie", "auggie"),
    agent("continue", "Continue", "cn"),
    agent("rovo", "Rovo Dev", "acli rovodev run"),
    agent("hermes", "Hermes", "hermes --tui"),
    agent("grok", "Grok", "grok"),
    agent("devin", "Devin", "devin"),
    agent("antigravity", "Antigravity", "agy"),
    agent("qoder", "Qoder CLI", "qodercli"),
    agent("mistral-vibe", "Mistral Vibe", "vibe"),
    agent("pi", "Pi", "pi"),
    agent("omp", "OMP", "omp"),
    agent("trae", "Trae", "traecli"),
    agent("jcode", "Jcode", "jcode"),
];

pub fn find_agent(id: &str) -> Option<&'static AgentSpec> {
    AGENTS.iter().find(|a| a.id == id)
}

/// First token of the launch command, used to detect whether the agent is installed.
pub fn detect_binary(spec: &AgentSpec) -> &'static str {
    spec.launch_cmd.split_whitespace().next().unwrap_or(spec.launch_cmd)
}

pub fn is_installed(spec: &AgentSpec) -> bool {
    which(detect_binary(spec))
}

pub fn which(binary: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else { return false };
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT".into())
            .split(';')
            .map(str::to_string)
            .collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&path).any(|dir| exts.iter().any(|ext| dir.join(format!("{binary}{ext}")).is_file()))
}

/// Builds the shell input that launches `spec`, optionally with an initial prompt.
pub fn launch_line(spec: &AgentSpec, prompt: Option<&str>) -> String {
    match prompt.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => format!("{} {}\r", spec.launch_cmd, shell_quote(p)),
        None => format!("{}\r", spec.launch_cmd),
    }
}

pub fn shell_quote(s: &str) -> String {
    if cfg!(windows) {
        // PowerShell (the default Windows shell) treats single quotes literally and escapes ' as ''.
        format!("'{}'", s.replace('\'', "''"))
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}
