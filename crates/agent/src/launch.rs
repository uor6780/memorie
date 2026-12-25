//! `memorie hook launch`: an earlier version ran it before each subagent, to choose between its short type and
//! the full one. The type Memorie writes now has every tool, so there is nothing to choose. Settings that still
//! have the hook get an answer that changes nothing until the next install removes it.

use crate::{connect::changed, jsonc};
use serde_json::Value;

const EVENT: &str = "PreToolUse";
const COMMAND: &str = " hook launch";

/// Whatever is about to start, it starts as it was asked for.
pub fn launch() -> &'static str {
    "{}"
}

fn is_ours(group: &Value) -> bool {
    group["hooks"].as_array().is_some_and(|list| !list.is_empty() && list.iter().all(is_our_hook))
}

fn is_our_hook(hook: &Value) -> bool {
    hook["command"]
        .as_str()
        .and_then(|command| command.strip_suffix(COMMAND))
        .is_some_and(|program| crate::connect::is_program(program.trim_matches(['\'', '"'])))
}

fn has_hook(settings: &Value) -> bool {
    settings["hooks"][EVENT].as_array().is_some_and(|groups| groups.iter().any(is_ours))
}

/// `text` without our hook and every other byte as it was, or nothing when it is not there.
pub(crate) fn without_hook(text: &str) -> Option<String> {
    let settings = jsonc::parse(text).ok()?;
    let clean = if has_hook(&settings) { jsonc::remove_hook(text, EVENT, is_ours)? } else { text.to_owned() };
    // The person may have put one of theirs next to it, in the same group.
    let mut settings = jsonc::parse(&clean).ok()?;
    let mut is_shared = false;
    let groups = settings.pointer_mut("/hooks/PreToolUse").and_then(Value::as_array_mut);
    for list in groups.into_iter().flatten().filter_map(|group| group.get_mut("hooks")?.as_array_mut()) {
        let before = list.len();
        list.retain(|hook| !is_our_hook(hook));
        is_shared |= list.len() < before;
    }
    if is_shared { changed(&clean, &settings).ok() } else { Some(clean).filter(|clean| clean != text) }
}
