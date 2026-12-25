use regex::{Captures, Regex};
use std::{borrow::Cow, sync::LazyLock};

const MASK: &str = "[redacted]";

static PRIVATE_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"-----BEGIN [A-Z ]*PRIVATE KEY(?: BLOCK)?-----(?:[^"'`]*?-----END [A-Z ]*PRIVATE KEY(?: BLOCK)?-----|(?:(?:\s|\\n)*[A-Za-z0-9+/=]{30,})+)"#,
    )
    .unwrap()
});

static PROVIDER_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"\b(?:",
        r"sk-[A-Za-z0-9_-]{20,}",
        r"|gh[pousr]_[A-Za-z0-9]{30,}",
        r"|github_pat_[A-Za-z0-9_]{30,}",
        r"|glpat-[A-Za-z0-9_-]{20,}",
        r"|xox[abeoprs]-[A-Za-z0-9-]{10,}",
        r"|xapp-[A-Za-z0-9-]{20,}",
        r"|(?:AKIA|ASIA)[0-9A-Z]{16}\b",
        r"|AIza[A-Za-z0-9_-]{35}",
        r"|ya29\.[A-Za-z0-9_-]{20,}",
        r"|(?:sk|rk|pk)_(?:live|test)_[A-Za-z0-9]{10,}",
        r"|whsec_[A-Za-z0-9+/=]{20,}",
        r"|npm_[A-Za-z0-9]{36}",
        r"|pypi-[A-Za-z0-9_-]{40,}",
        r"|hf_[A-Za-z0-9]{30,}",
        r"|gsk_[A-Za-z0-9]{30,}",
        r"|xai-[A-Za-z0-9]{40,}",
        r"|SG\.[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{16,}",
        r"|do[opr]_v1_[a-f0-9]{40,}",
        r"|shp(?:at|ca|pa|ss)_[a-fA-F0-9]{32}",
        r"|sbp_[a-f0-9]{40}",
        r"|AGE-SECRET-KEY-1[A-Z0-9]{50,}",
        r"|eyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
        r")",
    ))
    .unwrap()
});

static AUTH_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(\bauthorization[\x22']?\s*[:=]\s*[\x22']?(?:basic|token|digest|apikey)\s+|\bbearer\s+)([A-Za-z0-9._~+/=-]{8,})",
    )
    .unwrap()
});

static URL_CREDENTIALS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(://[^\s:/@"'<>]{0,200}:)([^\s/@"'<>]{1,400})@"#).unwrap());

static CURL_USER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(\bcurl\b[^\n]*?\s(?:-u|--user)[ =]?["']?[^\s:"']+:)([^\s"']+)"#).unwrap()
});

static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(api[_-]?key|access[_-]?key|private[_-]?key|encryption[_-]?key|signing[_-]?key|account[_-]?key|secret|password|passwd|passphrase|pwd|token|credential|cookie|pass\b|(?-i:_KEY|_SALT)\b)([\w-]{0,40}\\?["']?(?:\s{0,3}(?:=>|:=|=|:)\s{0,3}|[ ]))(\\?"[^"\n]*"|'[^'\n]*'|[^\s"',;]+)"#,
    )
    .unwrap()
});

/// Tokens given as the user name of a URL, and webhook addresses, which work as passwords.
static URL_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(https?://)([A-Za-z0-9_-]{20,})@|(hooks\.slack\.com/services/)([A-Za-z0-9/]{20,})").unwrap()
});

static PASSWORD_FLAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(\bsshpass\s+-p\s*|\b(?:mysql|mysqldump|mariadb)\b[^\n;|]*?\s-p)([^\s"']{4,})"#).unwrap()
});

/// Fixed parts of the keys in `PROVIDER_KEY`; one of them is in every match.
const PROVIDER_MARKS: &[&str] = &[
    "sk-", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "glpat-", "xox", "xapp-", "AKIA",
    "ASIA", "AIza", "ya29.", "_live_", "_test_", "whsec_", "npm_", "pypi-", "hf_", "gsk_", "xai-",
    "SG.", "_v1_", "shpat_", "shpca_", "shppa_", "shpss_", "sbp_", "AGE-SECRET-KEY", "eyJ",
];
const SECRET_WORDS: &[&str] = &[
    "secret", "password", "passwd", "passphrase", "pwd", "token", "credential", "cookie",
];
const KEY_KINDS: &[&str] = &["api", "access", "private", "encryption", "signing", "account"];

/// For text an agent wrote: without hidden letters, which could split a key, and without credentials.
pub fn clean(text: &str) -> String {
    redact(&visible(text))
}

/// Drops control codes and letters nobody sees, which can hide text from the person or change how it reads.
pub fn visible(text: &str) -> String {
    let mut before = ' ';
    text.chars()
        .filter(|&letter| {
            let hidden = match letter {
                '\n' | '\t' | '\r' => false,
                // These join letters in some languages and emoji, never plain ASCII.
                '\u{200c}' | '\u{200d}' => before.is_ascii(),
                '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{feff}' => true,
                '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{e0000}'..='\u{e007f}' => true,
                letter => letter.is_control(),
            };
            if !hidden {
                before = letter;
            }
            !hidden
        })
        .collect()
}

/// Everything that a reader may take for the end of a line.
pub const BREAKS: [char; 7] = ['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'];

/// The same text with every line after the first moved in, so that no value starts a line of its own in a list.
pub fn indented(text: &str) -> String {
    text.replace("\r\n", "\n").split(BREAKS).collect::<Vec<_>>().join("\n    ")
}

/// Replaces credentials with a marker and leaves everything else as it was.
///
/// Building a pattern costs more than searching most texts, and every hook is a new process, so
/// each pattern is built only when the text has a word it needs.
pub fn redact(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    // The two other letters that match 's' and 'k' when case is ignored.
    let folded = lower.contains(['\u{17f}', '\u{212a}']);
    let has = |words: &[&str]| words.iter().any(|word| text.contains(word));
    let has_word = |words: &[&str]| folded || words.iter().any(|word| lower.contains(word));

    let mut text = Cow::Borrowed(text);
    if has(&["PRIVATE KEY"]) {
        apply(&mut text, &PRIVATE_KEY, |_| Some(MASK.to_owned()));
    }
    if has(PROVIDER_MARKS) {
        apply(&mut text, &PROVIDER_KEY, |found| {
            // Names such as sk-loading-indicator-wrapper are not keys.
            has_digit(&found[0]).then(|| MASK.to_owned())
        });
    }
    if has_word(&["authorization", "bearer"]) {
        apply(&mut text, &AUTH_HEADER, |found| {
            (has_digit(&found[2]) || found[2].len() >= 24).then(|| format!("{}{MASK}", &found[1]))
        });
    }
    if has(&["://"]) && has(&["@"]) {
        apply(&mut text, &URL_CREDENTIALS, |found| {
            (!is_reference(&found[2])).then(|| format!("{}{MASK}@", &found[1]))
        });
    }
    if has(&["curl"]) {
        apply(&mut text, &CURL_USER, |found| {
            (!is_reference(&found[2])).then(|| format!("{}{MASK}", &found[1]))
        });
    }
    if has(&["://"]) && has(&["@", "hooks.slack.com"]) {
        apply(&mut text, &URL_TOKEN, |found| {
            Some(match found.get(1) {
                Some(scheme) => format!("{}{MASK}@", scheme.as_str()),
                None => format!("{}{MASK}", &found[3]),
            })
        });
    }
    if has(&["sshpass", "mysql", "mariadb"]) {
        apply(&mut text, &PASSWORD_FLAG, |found| {
            (!is_reference(&found[2])).then(|| format!("{}{MASK}", &found[1]))
        });
    }
    if has_word(SECRET_WORDS)
        || has_word(&["pass=", "pass:", "pass =", "pass :", "pass\"", "pass'", "--pass "])
        || has(&["_KEY", "_SALT"])
        || names_a_key(&lower)
    {
        let source = text.clone();
        apply(&mut text, &ASSIGNMENT, |found| assignment(&source, found));
    }
    text.into_owned()
}

fn names_a_key(lower: &str) -> bool {
    lower.match_indices("key").any(|(at, _)| {
        let before = &lower[..at];
        let before = before.strip_suffix(['_', '-']).unwrap_or(before);
        KEY_KINDS.iter().any(|kind| before.ends_with(kind))
    })
}

fn apply(text: &mut Cow<str>, pattern: &Regex, change: impl Fn(&Captures) -> Option<String>) {
    let changed = match pattern.replace_all(text, |found: &Captures| {
        change(found).unwrap_or_else(|| found[0].to_owned())
    }) {
        Cow::Borrowed(_) => return,
        Cow::Owned(changed) => changed,
    };
    *text = Cow::Owned(changed);
}

fn assignment(source: &str, found: &Captures) -> Option<String> {
    let word = found.get(1)?;
    let middle = &found[2];
    let value = &found[3];
    let before = &source[..word.start()];
    let prefix = &before[before
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .map_or(0, |at| at + before[at..].chars().next().map_or(1, char::len_utf8))..];
    let suffix_len = middle
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .unwrap_or(middle.len());
    let suffix = middle[..suffix_len].to_ascii_lowercase();

    // "--password value" is a credential; "password value" in a sentence is not.
    let has_operator = middle.contains(['=', ':']);
    if !has_operator && !prefix.starts_with("--") {
        return None;
    }
    if word.as_str().eq_ignore_ascii_case("pass")
        && prefix.ends_with(|c: char| c.is_ascii_alphanumeric())
    {
        return None;
    }
    if !describes_secret(&suffix) {
        return None;
    }

    let name = format!("{prefix}{}{}", word.as_str(), &middle[..suffix_len]);
    let environment = name.len() > 2
        && !name.contains(|c: char| c.is_ascii_lowercase())
        && !middle.contains(char::is_whitespace);
    let password = word.as_str().to_ascii_lowercase().starts_with("pass")
        || word.as_str().eq_ignore_ascii_case("pwd");

    let (open, inner, close) = unquote(value);
    let quoted = !open.is_empty();
    if inner.starts_with(MASK) || is_reference(inner) || inner.contains(char::is_whitespace) {
        return None;
    }
    let has_letter = inner.contains(|c: char| c.is_ascii_alphabetic());
    let mixed = has_digit(inner) && has_letter;
    let secret = if environment || prefix.starts_with("--") {
        inner.len() >= 6 && (has_letter || password)
    } else if quoted {
        if password {
            inner.len() >= 4 && !is_placeholder(inner)
        } else {
            inner.len() >= 8 && (mixed || (inner.len() >= 24 && !inner.contains(['.', '-', '_', '/'])))
        }
    } else {
        let code = inner.contains(['(', ')', '[', ']', '{', '}', '<', '>', '&', '|'])
            || inner.contains("::")
            || inner.starts_with(['=', '/', '.', '*', '!', '?', '+'])
            || inner
                .to_ascii_lowercase()
                .contains(&word.as_str().to_ascii_lowercase());
        !code && mixed && inner.len() >= if password { 6 } else { 12 }
    };
    if !secret || is_placeholder(inner) {
        return None;
    }
    Some(format!("{}{middle}{open}{MASK}{close}", word.as_str()))
}

/// The rest of the name tells a secret (`token_value`) from facts about one (`token_count`).
fn describes_secret(suffix: &str) -> bool {
    const FACTS: &[&str] = &[
        "s", "count", "limit", "name", "id", "type", "url", "uri", "path", "file", "field", "label",
        "length", "len", "size", "index", "kind", "ttl", "expiry", "policy", "hint", "error", "budget",
        "usage", "endpoint", "regex", "pattern", "version",
    ];
    if suffix.starts_with("iz") || suffix.starts_with("is") || suffix == "s" {
        return false;
    }
    let last = suffix.rsplit(['_', '-']).next().unwrap_or(suffix);
    suffix.is_empty() || !FACTS.iter().any(|fact| last == *fact || (fact.len() > 2 && suffix.ends_with(fact)))
}

fn unquote(value: &str) -> (&str, &str, &str) {
    for open in ["\\\"", "\"", "'"] {
        if value.starts_with(open) && value.len() >= open.len() * 2 && value.ends_with(open) {
            return (open, &value[open.len()..value.len() - open.len()], open);
        }
    }
    if let Some(rest) = value.strip_prefix("\\\"") {
        return ("\\\"", rest.trim_end_matches('"'), "\"");
    }
    ("", value, "")
}

fn has_digit(text: &str) -> bool {
    text.bytes().any(|byte| byte.is_ascii_digit())
}

/// Variables and templates point to a secret without containing it.
fn is_reference(value: &str) -> bool {
    value.starts_with(['$', '%', '<', '{']) || value.contains("${") || value.contains("{{")
}

fn is_placeholder(value: &str) -> bool {
    const WORDS: &[&str] = &[
        "string", "text", "password", "required", "null", "undefined", "none", "true", "false",
        "changeme", "example", "current-password", "new-password", "optional", "boolean", "hidden",
    ];
    let lower = value.to_ascii_lowercase();
    WORDS.contains(&lower.as_str())
        || lower.starts_with("your")
        || lower.starts_with("process.env")
        || lower.chars().all(|c| matches!(c, '*' | 'x' | '.' | '-' | '_'))
}
