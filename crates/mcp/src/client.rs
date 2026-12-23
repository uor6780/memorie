/// Words in the names clients give themselves, and the id that signs what they save. The first match
/// wins, so an editor built on another one comes before it.
const KNOWN: &[(&str, &str)] = &[
    ("claude", "claude"),
    ("codex", "codex"),
    ("cursor", "cursor"),
    ("windsurf", "windsurf"),
    ("devin", "windsurf"),
    ("cline", "cline"),
    ("roo", "roo"),
    ("kilo", "kilo"),
    ("kiro", "kiro"),
    ("continue", "continue"),
    ("copilot", "copilot-cli"),
    ("antigravity", "antigravity"),
    ("qwen", "qwen"),
    ("gemini", "gemini"),
    ("opencode", "opencode"),
    ("zed", "zed"),
    ("junie", "junie"),
    ("amp", "amp"),
    ("goose", "goose"),
    ("warp", "warp"),
    ("droid", "droid"),
    ("factory", "droid"),
    ("vscode", "vscode"),
    ("visual-studio-code", "vscode"),
];
/// Names Memorie uses for the person and for itself.
const RESERVED: &[&str] = &["you", "user", "memorie"];
const MAX_NAME: usize = 40;

/// The id of a client from the name it gives. An unknown name is kept as a short safe word.
pub fn client_id(name: &str) -> String {
    let words: Vec<String> = name
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    let slug = words.join("-");
    let whole = format!("-{slug}-");
    if let Some((_, id)) = KNOWN.iter().find(|(known, _)| whole.contains(&format!("-{known}-"))) {
        return (*id).to_owned();
    }
    let short: String = slug.chars().take(MAX_NAME).collect();
    match short.trim_end_matches('-') {
        "" => "agent".to_owned(),
        name if RESERVED.contains(&name) => format!("agent-{name}"),
        name => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::client_id;

    #[test]
    fn clients_sign_with_their_id_or_a_safe_name() {
        for (name, id) in [
            ("claude-code", "claude"),
            ("codex-mcp-client", "codex"),
            ("cursor-vscode", "cursor"),
            ("gemini-cli-mcp-client", "gemini"),
            ("Visual Studio Code", "vscode"),
            ("Roo Code", "roo"),
            ("Example Agent", "example-agent"),
            ("root <b>\n", "root-b"),
            ("Memorie", "agent-memorie"),
            ("--", "agent"),
        ] {
            assert_eq!(client_id(name), id);
        }
    }
}
