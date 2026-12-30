// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::mcp::clients::CLIENTS;

pub const NATIVE: &[&str] = &["inspect", "boot", "play", "gpu", "mcp", "explain", "completion", "help"];
pub const SHELLS: &[&str] = &["powershell", "bash", "zsh"];

struct Cmd {
    name: &'static str,
    subs: &'static [&'static str],
    opts: &'static [&'static str],
}
const fn c(name: &'static str, subs: &'static [&'static str], opts: &'static [&'static str]) -> Cmd {
    Cmd { name, subs, opts }
}

const COMMON: &[&str] = &["--json", "--format", "--quiet", "--lang", "--color", "--help"];
const NATIVE_COMMON: &[&str] = &["--color", "--help"];
const TOP: &[&str] = &["--help", "--version", "--color"];

const LAUNCHER: &[Cmd] = &[
    c("list", &[], &[]),
    c("prepare", &[], &["--level", "--console"]),
    c("warmup", &[], &["--console"]),
    c("launch", &[], &["--profile", "--console"]),
    c("bench", &[], &[
        "--zones", "--warm", "--profile", "--console", "--sweep", "--values", "--reference-runs", "--set", "--matrix", "--matrix-file", "--strategy",
        "--order", "--seed", "--repeat", "--max-games", "--throwaway", "--shots", "--dry-run", "--resume", "--prep-essential",
    ]),
    c("settings", &["catalogue", "get", "validate", "apply", "restore", "set", "reset"], &["--scope", "--profile", "--backup"]),
    c("config", &[], &[]),
    c("status", &[], &["--wait-prep", "--timeout", "--job", "--cursor", "--wait"]),
    c("schema", &[], &[]),
    c("profile", &["list", "show", "save", "delete"], &["--from", "--set"]),
    c("results", &["list", "show", "compare", "frames", "csv"], &["--limit", "--detail", "--zone", "--step-ms", "--offset"]),
    c("sessions", &["list", "show"], &["--limit"]),
    c("shots", &["list", "get", "pair"], &["--max-width", "--crop", "--inline"]),
    c("stop", &[], &["--job"]),
    c("changelog", &[], &[]),
    c("live", &[], &["--watch", "--count", "--interval"]),
    c("stop-game", &[], &[]),
    c("recommend", &[], &["--apply"]),
    c("vram", &[], &["--set"]),
    c("doctor", &[], &[]),
    c("crash", &["list", "show"], &["--limit"]),
    c("logs", &[], &["--launcher", "--engine", "--tail"]),
    c("saves", &["list", "snapshot", "restore"], &[]),
    c("mods", &["list", "check", "add", "enable", "disable", "status"], &["--dry-run", "--replace"]),
    c("shaders", &["status", "clear"], &[]),
    c("controls", &["export", "import"], &[]),
    c("version", &[], &[]),
    c("open", &["data", "logs", "captures", "saves", "shaders"], &[]),
];
const OWN: &[Cmd] = &[
    c("inspect", &[], &["--json"]),
    c("boot", &[], &["--python", "--console", "--processor-info", "--host-topology"]),
    c("play", &[], &["--python", "--console", "--processor-info", "--host-topology", "--reference"]),
    c("gpu", &[], &["--adapter"]),
    c("mcp", &[], &["--print-config", "--install", "--uninstall", "--clients", "--yes", "--json"]),
    c("explain", &[], &["--json"]),
    c("completion", SHELLS, &[]),
    c("help", &[], &[]),
];
const VALUES: &[(&str, &[&str])] = &[
    ("--format", &["json", "table", "csv"]),
    ("--lang", &["en", "fr"]),
    ("--color", &["auto", "always", "never"]),
    ("--level", &["essential", "complete"]),
    ("--console", &["series-x", "series-s"]),
    ("--strategy", &["oat", "grid"]),
    ("--order", &["interleaved", "random"]),
    ("--throwaway", &["auto", "on", "off"]),
    ("--shots", &["default", "all", "off"]),
    ("--scope", &["graphics", "title", "all"]),
    ("--detail", &["summary", "full"]),
];

struct Model {
    top: Vec<String>,
    commands: Vec<(String, Vec<String>, Vec<String>)>,
    values: Vec<(String, Vec<String>)>,
}
fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}
fn model(changelog: bool) -> Model {
    let launcher: Vec<&Cmd> = LAUNCHER.iter().filter(|c| changelog || c.name != "changelog").collect();
    let names: Vec<String> = OWN.iter().chain(launcher.iter().copied()).map(|c| c.name.to_string()).collect();
    let codes: Vec<String> = crate::problem::registry()["codes"].as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
    let mut commands: Vec<(String, Vec<String>, Vec<String>)> = OWN
        .iter()
        .map(|c| {
            let subs = match c.name {
                "help" => names.clone(),
                "explain" => codes.clone(),
                _ => strings(c.subs),
            };
            (c.name.to_string(), subs, [strings(c.opts), strings(NATIVE_COMMON)].concat())
        })
        .collect();
    commands.extend(launcher.iter().map(|c| (c.name.to_string(), strings(c.subs), [strings(c.opts), strings(COMMON)].concat())));
    let all: Vec<&str> = CLIENTS.iter().map(|c| c.id).collect();
    let writable: Vec<&str> = CLIENTS.iter().filter(|c| c.mode() == "install").map(|c| c.id).collect();
    let mut values: Vec<(String, Vec<String>)> = VALUES.iter().map(|(k, v)| (k.to_string(), strings(v))).collect();
    values.push(("--print-config".into(), strings(&all)));
    values.push(("--install".into(), strings(&writable)));
    values.push(("--uninstall".into(), strings(&writable)));
    Model { top: [names, strings(TOP)].concat(), commands, values }
}

fn powershell(m: &Model) -> String {
    let list = |words: &[String]| {
        if words.is_empty() { "@()".to_string() } else { format!("@({})", words.iter().map(|w| format!("'{w}'")).collect::<Vec<_>>().join(", ")) }
    };
    let mut out = String::from(
        "# coroq-cli completion for PowerShell. Install: coroq-cli completion powershell | Out-String | Invoke-Expression (add that line to $PROFILE to keep it).\n\
         Register-ArgumentCompleter -Native -CommandName coroq-cli, coroq-cli.exe -ScriptBlock {\n    param($wordToComplete, $commandAst, $cursorPosition)\n    $subs = @{\n",
    );
    for (name, subs, _) in m.commands.iter().filter(|c| !c.1.is_empty()) {
        out.push_str(&format!("        '{name}' = {}\n", list(subs)));
    }
    out.push_str("    }\n    $opts = @{\n");
    for (name, _, opts) in &m.commands {
        out.push_str(&format!("        '{name}' = {}\n", list(opts)));
    }
    out.push_str("    }\n    $values = @{\n");
    for (opt, values) in &m.values {
        out.push_str(&format!("        '{opt}' = {}\n", list(values)));
    }
    out.push_str(&format!("    }}\n    $top = {}\n", list(&m.top)));
    out.push_str(
        "    $words = @($commandAst.CommandElements | Where-Object { $_.Extent.EndOffset -lt $cursorPosition } | ForEach-Object { $_.ToString() })\n    \
         $n = $words.Count\n    $cmd = if ($n -ge 2) { $words[1] } else { '' }\n    $prev = if ($n -ge 1) { $words[$n - 1] } else { '' }\n    \
         if ($n -ge 2 -and $values.ContainsKey($prev)) { $list = $values[$prev] }\n    elseif ($n -le 1) { $list = $top }\n    else {\n        \
         $list = @()\n        if ($n -eq 2 -and $subs.ContainsKey($cmd)) { $list += $subs[$cmd] }\n        if ($opts.ContainsKey($cmd)) { $list += $opts[$cmd] }\n    }\n    \
         $list | Where-Object { $_ -like \"$wordToComplete*\" } | ForEach-Object {\n        \
         [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', $_)\n    }\n}\n",
    );
    out
}

fn bash(m: &Model) -> String {
    let mut out = String::from(
        "# coroq-cli completion for bash. Install: source <(coroq-cli completion bash) (add that line to ~/.bashrc to keep it).\n_coroq_cli() {\n    \
         local cur=\"${COMP_WORDS[COMP_CWORD]}\" prev=\"${COMP_WORDS[COMP_CWORD-1]}\" cmd=\"${COMP_WORDS[1]}\" words=\"\"\n    case \"$prev\" in\n",
    );
    for (opt, values) in &m.values {
        out.push_str(&format!("        {opt}) words=\"{}\" ;;\n", values.join(" ")));
    }
    out.push_str(&format!(
        "    esac\n    if [ -z \"$words\" ]; then\n        if [ \"$COMP_CWORD\" -le 1 ]; then\n            words=\"{}\"\n        else\n            case \"$cmd\" in\n",
        m.top.join(" ")
    ));
    for (name, subs, opts) in &m.commands {
        let subs = if subs.is_empty() { String::new() } else { format!("[ \"$COMP_CWORD\" -eq 2 ] && words=\"{}\"; ", subs.join(" ")) };
        out.push_str(&format!("                {name}) {subs}words=\"$words {}\" ;;\n", opts.join(" ")));
    }
    out.push_str(
        "            esac\n        fi\n    fi\n    COMPREPLY=($(compgen -W \"$words\" -- \"$cur\"))\n}\ncomplete -F _coroq_cli coroq-cli coroq-cli.exe\n",
    );
    out
}

fn zsh(m: &Model) -> String {
    let mut out = String::from(
        "#compdef coroq-cli coroq-cli.exe\n# coroq-cli completion for zsh. Install: coroq-cli completion zsh > \"${fpath[1]}/_coroq-cli\", then restart zsh; or source <(coroq-cli completion zsh).\n\
         _coroq_cli() {\n    local prev=${words[CURRENT-1]} cmd=${words[2]}\n    local -a list\n    case $prev in\n",
    );
    for (opt, values) in &m.values {
        out.push_str(&format!("        {opt}) list=({}) ;;\n", values.join(" ")));
    }
    out.push_str(&format!(
        "    esac\n    if (( ${{#list}} == 0 )); then\n        if (( CURRENT <= 2 )); then\n            list=({})\n        else\n            case $cmd in\n",
        m.top.join(" ")
    ));
    for (name, subs, opts) in &m.commands {
        let subs = if subs.is_empty() { String::new() } else { format!("(( CURRENT == 3 )) && list+=({}); ", subs.join(" ")) };
        out.push_str(&format!("                {name}) {subs}list+=({}) ;;\n", opts.join(" ")));
    }
    out.push_str(
        "            esac\n        fi\n    fi\n    compadd -- $list\n}\n\
         if [ \"$funcstack[1]\" = \"_coroq_cli\" ]; then _coroq_cli \"$@\"; else compdef _coroq_cli coroq-cli coroq-cli.exe; fi\n",
    );
    out
}

pub fn script(shell: &str, changelog: bool) -> Option<String> {
    let m = model(changelog);
    match shell {
        "powershell" => Some(powershell(&m)),
        "bash" => Some(bash(&m)),
        "zsh" => Some(zsh(&m)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_script_says_how_to_install_it() {
        let ps = script("powershell", true).unwrap();
        assert!(ps.starts_with("# coroq-cli completion for PowerShell. Install: coroq-cli completion powershell | Out-String | Invoke-Expression"));
        assert!(ps.contains("Register-ArgumentCompleter -Native -CommandName coroq-cli, coroq-cli.exe -ScriptBlock {"));
        let sh = script("bash", true).unwrap();
        assert!(sh.starts_with("# coroq-cli completion for bash. Install: source <(coroq-cli completion bash)"));
        assert!(sh.ends_with("complete -F _coroq_cli coroq-cli coroq-cli.exe\n"));
        let z = script("zsh", true).unwrap();
        assert!(z.starts_with("#compdef coroq-cli coroq-cli.exe\n# coroq-cli completion for zsh. Install: "));
        assert!(z.contains("compadd -- $list"));
        assert!(script("fish", true).is_none());
        assert_eq!(ps.matches('{').count(), ps.matches('}').count());
        assert_eq!(ps.matches('(').count(), ps.matches(')').count());
    }

    #[test]
    fn the_scripts_know_every_command() {
        for shell in SHELLS {
            let s = script(shell, true).unwrap();
            for name in NATIVE.iter().chain(LAUNCHER.iter().map(|c| &c.name)) {
                assert!(s.contains(*name), "{shell} {name}");
            }
            for word in ["catalogue", "snapshot", "captures", "--format", "series-s", "claude-desktop", "lmstudio", "opencode", "start.engine-missing", "stop-game"] {
                assert!(s.contains(word), "{shell} {word}");
            }
            assert!(!s.contains("'send'") && !s.contains(" send ") && !s.contains("send)"), "{shell}");
        }
        assert!(!script("bash", false).unwrap().contains("changelog"));
        let ps = script("powershell", true).unwrap();
        assert!(ps.contains("'settings' = @('catalogue', 'get', 'validate', 'apply', 'restore', 'set', 'reset')"));
        assert!(ps.contains("'--install' = @('claude-desktop', 'claude-code', 'cursor', 'vscode', 'windsurf', 'codex', 'gemini', 'lmstudio', 'opencode')"));
        assert!(ps.contains("'mods' = @('list', 'check', 'add', 'enable', 'disable', 'status')"));
    }
}
