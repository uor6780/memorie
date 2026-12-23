//! Changes one server in a JSON settings file and leaves every other byte, comments included.

use crate::connect::member;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

/// The same text with comments and trailing commas as spaces, so positions stay the same.
fn plain(text: &str) -> String {
    let mut out = text.as_bytes().to_vec();
    let (mut at, mut comma) = (0, None);
    while at < out.len() {
        match out[at] {
            b'"' => {
                comma = None;
                at += 1;
                while at < out.len() && out[at] != b'"' {
                    at += if out[at] == b'\\' { 2 } else { 1 };
                }
            }
            b'/' if matches!(out.get(at + 1), Some(b'/' | b'*')) => {
                let is_line = out[at + 1] == b'/';
                let rest = &text.as_bytes()[at + 2..];
                let length = if is_line {
                    rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len())
                } else {
                    rest.windows(2).position(|pair| pair == b"*/").map_or(rest.len(), |end| end + 2)
                };
                let end = at + 2 + length;
                out[at..end].iter_mut().filter(|b| **b != b'\n').for_each(|b| *b = b' ');
                at = end;
                continue;
            }
            b',' => comma = Some(at),
            b'}' | b']' => {
                if let Some(comma) = comma.take() {
                    out[comma] = b' ';
                }
            }
            byte if byte.is_ascii_whitespace() => {}
            _ => comma = None,
        }
        at += 1;
    }
    String::from_utf8(out).unwrap_or_default()
}

pub(crate) fn parse(text: &str) -> Result<Value> {
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    let value: Value = serde_json::from_str(&plain(text)).context("it is not valid JSON")?;
    ensure!(value.is_object(), "it is not a JSON object");
    Ok(value)
}

/// Writes `value` as `key.name`.
pub(crate) fn set(old: &str, key: &str, name: &str, value: &Value) -> Result<String> {
    let mut wanted = parse(old)?;
    if wanted.get(key).and_then(|servers| servers.get(name)) == Some(value) {
        return Ok(old.to_owned());
    }
    ensure!(wanted.get(key).is_none_or(Value::is_object), "'{key}' is not a JSON object");
    wanted[key][name] = value.clone();
    let clean = plain(old);
    if old.trim().is_empty() {
        return Ok(format!("{wanted:#}\n"));
    }
    let root = clean.find('{').context("it is not a JSON object")?;
    let text = match member(&clean, root, key) {
        None => add(old, root, key, &json!({name: value})),
        Some((_, servers, _)) => match member(&clean, servers, name) {
            None => add(old, servers, name, value),
            Some((_, start, end)) => format!("{}{value}{}", &old[..start], &old[end..]),
        },
    };
    checked(text, &wanted)
}

/// Removes `key.name`, and `key` when `set` created it. Returns nothing when `set` created the file.
pub(crate) fn unset(old: &str, key: &str, name: &str) -> Result<String> {
    let mut wanted = parse(old)?;
    let clean = plain(old);
    let root = clean.find('{').context("it is not a JSON object")?;
    let (key_start, servers, key_end) = member(&clean, root, key).context("the server is not there")?;
    let (start, _, end) = member(&clean, servers, name).context("the server is not there")?;
    let map = wanted[key].as_object_mut().context("it is not a JSON object")?;
    map.shift_remove(name);
    let made_file = old.starts_with(&format!("{{\n  {}: {{\n    {}: ", json!(key), json!(name)));
    let made_key = made_file || old[servers..].starts_with(&format!("{{{}:{{", json!(name)));
    let is_empty = map.is_empty() && made_key;
    if is_empty && let Some(all) = wanted.as_object_mut() {
        all.shift_remove(key);
        if made_file && all.is_empty() && plain(old) == old {
            return Ok(String::new());
        }
    }
    let (start, end) = if is_empty { (key_start, key_end) } else { (start, end) };
    checked(cut(old, &clean, start, end), &wanted)
}

pub(crate) fn add(old: &str, object: usize, name: &str, value: &Value) -> String {
    let rest = &old[object + 1..];
    let space = &rest[..rest.len() - rest.trim_start().len()];
    let comma = if plain(old)[object + 1..].trim_start().starts_with('}') { "" } else { "," };
    format!("{}{space}{}: {value}{comma}{rest}", &old[..=object], json!(name))
}

fn checked(text: String, wanted: &Value) -> Result<String> {
    ensure!(parse(&text)? == *wanted, "it is written in a way Memorie does not change");
    Ok(text)
}

/// Where each element of the list at `list` starts and ends.
fn items(text: &str, list: usize) -> Option<Vec<(usize, usize)>> {
    let skip = |at: usize| at + (text[at..].len() - text[at..].trim_start().len());
    let (mut all, mut at) = (Vec::new(), skip(list + 1));
    while !text[at..].starts_with(']') {
        let mut values = serde_json::Deserializer::from_str(&text[at..]).into_iter::<Value>();
        values.next()?.ok()?;
        let end = at + values.byte_offset();
        all.push((at, end));
        at = skip(end);
        if text[at..].starts_with(',') {
            at = skip(at + 1);
        }
    }
    Some(all)
}

/// Adds `group` at the end of the list `hooks.event`.
pub(crate) fn add_hook(text: &str, event: &str, group: &Value) -> Option<String> {
    let (_, hooks, _) = member(text, text.find('{')?, "hooks")?;
    let Some((_, list, _)) = member(text, hooks, event) else {
        return Some(add(text, hooks, event, &json!([group])));
    };
    text[list..].starts_with('[').then_some(())?;
    Some(match items(text, list)?.last() {
        Some((_, end)) => format!("{},{group}{}", &text[..*end], &text[*end..]),
        // The space tells a list that was already there from one Memorie made.
        None => format!("{} {group}{}", &text[..=list], &text[list + 1..]),
    })
}

/// Removes from `hooks.event` the groups that `is_ours` accepts, and the list when `add_hook` made it.
pub(crate) fn remove_hook(text: &str, event: &str, is_ours: impl Fn(&Value) -> bool) -> Option<String> {
    let (_, hooks, _) = member(text, text.find('{')?, "hooks")?;
    let Some((key, list, list_end)) = member(text, hooks, event) else { return Some(text.to_owned()) };
    let all = items(text, list)?;
    let Some(at) = all.iter().position(|(start, end)| {
        serde_json::from_str(&text[*start..*end]).is_ok_and(|group| is_ours(&group))
    }) else {
        return Some(text.to_owned());
    };
    let (start, end) = all[at];
    let cut = |start: usize, end: usize| format!("{}{}", &text[..start], &text[end..]);
    Some(if at > 0 {
        cut(all[at - 1].1, end)
    } else if let Some((next, _)) = all.get(1) {
        cut(start, *next)
    } else if start == list + 1 {
        let rest = &text[list_end..];
        match rest.trim_start().strip_prefix(',') {
            Some(tail) => format!("{}{tail}", text[..key].trim_end()),
            None => {
                let before = text[..key].trim_end();
                format!("{}{rest}", before.strip_suffix(',').unwrap_or(before))
            }
        }
    } else {
        cut(list + 1, end)
    })
}

/// `old` without the member between `start` and `end`, and without its comma.
fn cut(old: &str, clean: &str, start: usize, end: usize) -> String {
    // Our member took the comma after it, or the one before when it is the last.
    let after = &clean[end..];
    if after.trim_start().starts_with(',') {
        let tail = end + (after.len() - after.trim_start().len()) + 1;
        format!("{}{}", old[..start].trim_end(), &old[tail..])
    } else {
        let before = clean[..start].trim_end();
        match before.strip_suffix(',') {
            Some(before) => format!("{}{}{}", &old[..before.len()], &old[before.len() + 1..start], &old[end..]),
            None => format!("{}{}", old[..start].trim_end(), &old[end..]),
        }
    }
}

/// Removes `hooks` when only space is left in it. A bare `{}` was there before Memorie.
pub(crate) fn drop_empty_hooks(text: &str) -> Option<String> {
    let clean = plain(text);
    let (start, hooks, end) = member(&clean, clean.find('{')?, "hooks")?;
    let is_empty = clean[hooks..end].strip_prefix('{').is_some_and(|rest| rest != "}" && rest.trim() == "}");
    Some(if is_empty { cut(text, &clean, start, end) } else { text.to_owned() })
}

/// Removes the list of `event` when only space is left in it, as after an agent has laid the file
/// out again. A bare `[]` was there before Memorie.
pub(crate) fn drop_empty_event(text: &str, event: &str) -> Option<String> {
    let clean = plain(text);
    let (_, hooks, _) = member(&clean, clean.find('{')?, "hooks")?;
    let Some((start, list, end)) = member(&clean, hooks, event) else { return Some(text.to_owned()) };
    let is_empty = clean[list..end].strip_prefix('[').is_some_and(|rest| rest != "]" && rest.trim() == "]");
    Some(if is_empty { cut(text, &clean, start, end) } else { text.to_owned() })
}
