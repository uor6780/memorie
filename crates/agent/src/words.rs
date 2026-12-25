//! The person's own words from earlier chats: never reworded, the newest word on a subject wins.
//!
//! While they fit, they are given whole. When they do not, whole sentences are left out, never parts of one that
//! was kept: rules and decisions with their reasons stay longest, then what the new request is about, then the newest.

use crate::transcript::is_from_person;
use anyhow::Result;
use rusqlite::params;
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    sync::OnceLock,
};
use store::Store;

/// Room for the words when nobody says how much there is.
const MAX_CHARS: usize = 6_000;
/// Requests looked at, the newest: thousands of old ones must not slow the start of a chat.
const MAX_REQUESTS: i64 = 400;
/// What is read of them in all, so that the choice never makes a chat wait.
const MAX_READ: usize = 120_000;
/// Longest request read. More than this was pasted.
const MAX_REQUEST: usize = 20_000;
/// A sentence without a full stop is taken apart at its commas above this.
const LONG_SENTENCE: usize = 240;
/// Shorter answers only make sense with the question they answer.
const SHORT_ANSWER: usize = 80;
const MAX_QUESTION: usize = 200;
const SHORT_QUESTION: usize = 50;
/// Lines of code or output in a row that count as pasted.
const PASTED_LINES: usize = 4;
const GAP: &str = "[...]";
/// The tool of the prompts that hold the agent's questions with the person's answers.
const ASKED: &str = "AskUserQuestion";

/// One thing the person said, word for word. A cut text ends with the id where the rest is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub event: i64,
    pub session: String,
    pub ts: i64,
    pub text: String,
}

/// What the person said that still holds, the oldest first, without the chat `current`.
pub fn said(store: &Store, current: Option<&str>) -> Result<Vec<Said>> {
    said_for(store, current, None, MAX_CHARS)
}

/// The same in at most `max` characters. With a `prompt`, what it is about is the last to be left out.
pub fn said_for(store: &Store, current: Option<&str>, prompt: Option<&str>, max: usize) -> Result<Vec<Said>> {
    let mut all = requests(store, current)?;
    forget_repeats(&mut all);
    Ok(fit(all, prompt.unwrap_or_default(), max))
}

fn requests(store: &Store, current: Option<&str>) -> Result<Vec<Said>> {
    read(store, current, i64::MAX, "")
}

/// Requests before the event `before` with one of the `wanted` words.
fn older(store: &Store, current: Option<&str>, before: i64, wanted: &HashSet<String>) -> Result<Vec<Said>> {
    // The search index knows them at once, where reading every old request can take seconds.
    const FOUND: i64 = 2_000;
    let mut words: Vec<&String> = wanted.iter().filter(|word| word.chars().all(char::is_alphanumeric)).collect();
    words.sort_by_key(|word| (Reverse(word.len()), *word));
    let any: Vec<String> = words.iter().take(8).map(|word| format!("\"{word}\"*")).collect();
    if any.is_empty() {
        return Ok(Vec::new());
    }
    let mut query = store.conn.prepare_cached(
        "SELECT CAST(chunks.ref AS INTEGER) FROM chunks_fts JOIN chunks ON chunks.id = chunks_fts.rowid
         WHERE chunks_fts MATCH ?1 AND chunks.kind = 'chat' ORDER BY chunks_fts.rowid DESC LIMIT ?2",
    )?;
    let ids = query.query_map(params![any.join(" OR "), FOUND], |row| row.get::<_, i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let ids: Vec<String> = ids.into_iter().filter(|id| *id < before).take(MAX_REQUESTS as usize).map(|id| id.to_string()).collect();
    if ids.is_empty() { Ok(Vec::new()) } else { read(store, current, before, &format!("AND id IN ({})", ids.join(","))) }
}

fn read(store: &Store, current: Option<&str>, before: i64, filter: &str) -> Result<Vec<Said>> {
    let mut query = store.conn.prepare_cached(&format!(
        "SELECT id, session, ts, substr(body, 1, ?2), tool FROM events
         WHERE kind != 'tool' AND kind = 'prompt' AND session <> ?1 AND id < ?4 {filter} ORDER BY id DESC LIMIT ?3",
    ))?;
    let rows = query.query_map(params![current.unwrap_or_default(), MAX_REQUEST as i64, MAX_REQUESTS, before], |row| {
        let said = Said { event: row.get(0)?, session: row.get(1)?, ts: row.get(2)?, text: row.get(3)? };
        Ok((said, row.get::<_, Option<String>>(4)?))
    })?;
    let mut reply = store.conn.prepare_cached(
        "SELECT iif(kind = 'reply', body, '') FROM events WHERE session = ?1 AND id < ?2 AND kind != 'tool' ORDER BY id DESC LIMIT 1",
    )?;
    let mut found = Vec::new();
    let mut read = 0;
    for said in rows {
        let (mut said, tool) = said?;
        if tool.as_deref() == Some(ASKED) {
            said.text = answers(&said.text);
            if !said.text.is_empty() {
                found.push(said);
            }
            continue;
        }
        if !is_from_person(&said.text) || is_relayed(&said.text) {
            continue;
        }
        said.text = own_words(&said.text, said.event);
        if said.text.is_empty() {
            continue;
        }
        let length = said.text.chars().count();
        if length <= SHORT_ANSWER || length <= LONG_SENTENCE && !labels(&said.text).is_empty() {
            let before = reply.query_map(params![said.session, said.event], |row| row.get::<_, String>(0))?.next().transpose()?;
            match before.as_deref().filter(|_| !is_question(&said.text)).and_then(|reply| asked(reply, &said.text)) {
                Some(question) => said.text = answered(&said.text, &question),
                None if length > SHORT_ANSWER => {}
                None if is_small_talk(&said.text) => continue,
                None => {}
            }
        }
        read += said.text.len();
        found.push(said);
        if read > MAX_READ {
            break;
        }
    }
    found.reverse();
    Ok(found)
}

/// Other programs and agents write in the person's place, and say so at the start.
fn is_relayed(text: &str) -> bool {
    let start: String = text.trim_start().chars().take(200).collect::<String>().to_lowercase();
    start.starts_with("delegated task node:")
        || start.starts_with("stop hook feedback")
        || start.starts_with('[') && (start.contains("not the user") || start.contains("not the person"))
}

fn left_out(what: &str, lines: usize, event: i64) -> String {
    format!("[{what}: {lines} line{}, in event:{event}]", if lines == 1 { "" } else { "s" })
}

/// The text without pictures, pasted code and output: those are not the person's words.
pub(crate) fn own_words(text: &str, event: i64) -> String {
    let mut kept: Vec<String> = Vec::new();
    let mut pasted: Vec<&str> = Vec::new();
    let mut in_block = false;
    let mut quoted = 0;
    let close = |pasted: &mut Vec<&str>, kept: &mut Vec<String>, sure: bool| {
        if sure && !pasted.is_empty() || pasted.len() >= PASTED_LINES {
            kept.push(left_out("pasted", pasted.len(), event));
        } else {
            kept.extend(pasted.iter().map(|line| (*line).to_owned()));
        }
        pasted.clear();
    };
    for line in text.lines() {
        if quoted > 0 && !line.trim_start().starts_with('>') {
            kept.push(left_out("quoted", quoted, event));
            quoted = 0;
        }
        if line.trim_start().starts_with("```") {
            close(&mut pasted, &mut kept, in_block);
            in_block = !in_block;
        } else if !in_block && line.trim_start().starts_with('>') {
            // Somebody else's words, such as a mail.
            quoted += 1;
            continue;
        } else if in_block || is_output(line) {
            pasted.push(line);
        } else {
            close(&mut pasted, &mut kept, false);
            kept.push(line.trim_end().to_owned());
        }
    }
    close(&mut pasted, &mut kept, in_block);
    if quoted > 0 {
        kept.push(left_out("quoted", quoted, event));
    }
    let mut text = kept.join("\n");
    for mark in ["[Attached image", "[Image", "[Attached file"] {
        while let Some(at) = text.find(mark) {
            let end = text[at..].find(']').map_or(text.len(), |end| at + end + 1);
            text.replace_range(at..end, "");
        }
    }
    while text.contains("\n\n") {
        text = text.replace("\n\n", "\n");
    }
    text.trim().to_owned()
}

/// Looks like a line of a program, a log or a stack trace.
fn is_output(line: &str) -> bool {
    let line = line.trim();
    let starts = ["at ", "File \"", "Traceback", "error[", "error:", "warning:", "-->", "$ ", "| ", "+ ", "+++", "---", "@@", "INFO", "DEBUG", "WARN", "ERROR"];
    starts.iter().any(|start| line.starts_with(start)) || line.len() > 1 && line.ends_with(['{', '}', ';'])
}

/// Between an answer and the question it is given with.
const HAD_ASKED: &str = "(the agent had asked:";

/// Only the answer is the person's word, and it says little without the question.
fn answered(answer: &str, question: &str) -> String {
    format!("{} {HAD_ASKED} \"{question}\")", answer.trim())
}

/// The choices an answer starts with: 'B', '2', 'option 1 and 3, but ...'.
fn labels(answer: &str) -> Vec<String> {
    const BETWEEN: &[&str] = &["option", "options", "number", "opción", "opciones", "la", "el", "the", "and", "y", "yes", "sí", "si", "ok"];
    let words = answer.split_whitespace().map(|word| word.trim_matches(|letter: char| !letter.is_alphanumeric()).to_lowercase());
    let words = words.take_while(|word| BETWEEN.contains(&word.as_str()) || is_label(word));
    words.filter(|word| is_label(word) && word != "y").collect()
}

fn is_question(text: &str) -> bool {
    text.trim_end().ends_with('?')
}

fn is_label(word: &str) -> bool {
    let mut letters = word.chars();
    let is_letter = matches!((letters.next(), letters.next()), (Some(letter), None) if letter.is_ascii_alphabetic());
    is_letter || (1..=2).contains(&word.len()) && word.chars().all(|letter| letter.is_ascii_digit())
}

/// The lines of a reply with the choices the person took: 'B' alone tells a new chat nothing.
fn chosen(reply: &str, answer: &str) -> Vec<String> {
    let labels = labels(answer);
    if labels.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(usize, String)> = Vec::new();
    // From the end: an earlier list of the same reply is not the one that was asked about.
    for line in reply.lines().rev().take(60) {
        let line = line.trim_start_matches([' ', '-', '*', '#', '\u{2022}', '(', '_']);
        let line = ["Option ", "option ", "Opción ", "opción "].iter().find_map(|word| line.strip_prefix(word)).unwrap_or(line);
        let label: String = line.chars().take_while(|letter| letter.is_alphanumeric()).take(3).collect();
        let marked = line[label.len()..].starts_with([')', '.', ':', '*']);
        if let Some(place) = labels.iter().position(|wanted| marked && *wanted == label.to_lowercase())
            && found.iter().all(|(known, _)| *known != place)
        {
            let text = line.replace("**", "").split_whitespace().collect::<Vec<_>>().join(" ");
            found.push((place, digest::shorten(&text, MAX_QUESTION)));
        }
    }
    found.sort();
    found.into_iter().map(|(_, line)| line).collect()
}

/// What the person's short answer is about: the question a reply ends with, and the choices that were taken.
fn asked(reply: &str, answer: &str) -> Option<String> {
    let parts: Vec<String> = last_question(reply).into_iter().chain(chosen(reply, answer)).collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// 'Question: ...' and 'Answer: ...', one pair after another.
fn answers(text: &str) -> String {
    let pairs = format!("\n{text}");
    let pairs = pairs.split("\nQuestion:").skip(1).filter_map(|pair| pair.split_once("\nAnswer:"));
    let pairs = pairs.filter(|(_, answer)| !answer.trim().is_empty());
    let pairs = pairs.map(|(question, answer)| answered(answer, &question.split_whitespace().collect::<Vec<_>>().join(" ")));
    pairs.collect::<Vec<_>>().join("\n")
}

/// The question a reply ends with.
fn last_question(reply: &str) -> Option<String> {
    let end: String = reply.trim_end().chars().rev().take(600).collect::<Vec<_>>().into_iter().rev().collect();
    let all = sentences(&end);
    let at = all.iter().rposition(|sentence| sentence.trim_end_matches(['*', '"', ')', ' ', '\n']).ends_with('?'))?;
    let flat = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let question = flat(all[at]);
    // 'Shall I?' asks about the sentence before it. The first one here may be cut.
    let is_list = |text: &str| text.trim_start().starts_with(['-', '*', '#', '\u{2022}', '|']) || text.contains("\n1") || text.trim_end().ends_with(':');
    if question.chars().count() < SHORT_QUESTION && at > 1 && !is_list(all[at - 1]) {
        let both = format!("{} {question}", flat(all[at - 1]));
        if both.chars().count() <= MAX_QUESTION {
            return Some(both);
        }
    }
    (question.chars().count() <= MAX_QUESTION).then_some(question)
}

/// Only a courtesy or a word to go on. Anything else may be a decision, however short: 'Use tabs'.
fn is_small_talk(text: &str) -> bool {
    const TALK: &str = "ok okay k yes yeah yep sure no thanks thank you thx please hi hello hey good morning afternoon evening night great nice \
        perfect cool fine well done go on ahead continue carry proceed next do it that again try now and how is are the going it's its what's \
        status progress finished ready much left long time bye \
        sí si vale gracias muchas por favor hola buenas buenos días dias tardes noches perfecto genial bien muy estupendo sigue seguir \
        continúa continua adelante dale venga hazlo listo ya y qué que tal cómo como va vas cuánto cuanto falta queda está esta estás \
        acabado terminado has otra vez ahora";
    let talk: HashSet<&str> = TALK.split_whitespace().collect();
    let text = text.to_lowercase().replace('\u{2019}', "'");
    text.split(|letter: char| !letter.is_alphanumeric() && letter != '\'').filter(|word| !word.is_empty()).all(|word| talk.contains(word))
}

/// How much a sentence is a rule or a decision that later work has to keep. The words are of a few languages; in
/// another one a sentence still counts for its age, its subject and how rare it is.
fn rule(text: &str) -> f64 {
    const STRICT: &str = "always never must mustn't only cannot can't don't dont won't forbidden nothing nobody neither unless except without \
        instead decided decision agreed exactly siempre nunca jamás solo sólo debe deben prohibido nada nadie ni sin salvo excepto \
        decidido decisión decidimos \
        jamais toujours uniquement seulement doit doivent sans aucun nie niemals immer nur muss müssen ohne kein keine verboten \
        sempre mai soltanto deve devono senza nessun apenas somente devem sem nenhum";
    const LOOSE: &str = "not no shall should because since so why rule agree prefer avoid keep leave stop whole every each until stays \
        anymore longer porque así regla prefiero evita deja dejamos queda quedamos exactamente cada mejor quiero hasta tiene tienen \
        ne pas parce donc plutôt chaque weil nicht damit lieber jede jeder non perché quindi ogni não então";
    // Room or time for one task ends with it.
    const PASSING: &str = "min mins minute minutes minutos minuto hour hours hora horas deadline";
    static KNOWN: OnceLock<HashMap<&str, f64>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| {
        let lists = [(LOOSE, 1.2), (STRICT, 2.5), (PASSING, -1.5)];
        lists.into_iter().flat_map(|(list, worth)| list.split_whitespace().map(move |word| (word, worth))).collect()
    });
    let text = text.to_lowercase().replace('\u{2019}', "'");
    let (mut best, mut passing) = (0.0, 0.0);
    for word in text.split(|letter: char| !letter.is_alphanumeric() && letter != '\'') {
        match known.get(word) {
            Some(worth) if *worth < 0.0 => passing = *worth,
            Some(worth) => best = f64::max(best, *worth),
            None => {}
        }
    }
    // Written without spaces between words, so looked for inside the text.
    const JOINED: &[&str] = &[
        "必ず", "絶対", "禁止", "だけ", "のみ", "ない", "ません", "から。", "ので", "決め", "必须", "必須", "不要", "不能", "只能", "永远", "絕不", "绝不",
        "因为", "因為", "决定", "決定", "반드시", "절대", "금지", "하지 마", "때문", "никогда", "всегда", "нельзя", "только", "потому",
    ];
    if best < 2.5 && !text.is_ascii() && JOINED.iter().any(|word| text.contains(word)) {
        best = 2.5;
    }
    best + passing
}

/// The same request again says nothing new. The last time counts.
fn forget_repeats(all: &mut Vec<Said>) {
    let mut seen = HashSet::new();
    all.reverse();
    all.retain(|said| seen.insert(said.text.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")));
    all.reverse();
}

fn first_word(text: &str) -> String {
    text.trim_start().chars().take_while(|letter| letter.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn gives_reason(text: &str) -> bool {
    // 'Which one?' asks, 'which nobody reads' explains.
    if text.find(['.', '!', '?', '\n']).is_some_and(|end| text[end..].starts_with('?')) {
        return false;
    }
    matches!(first_word(text).as_str(), "because" | "so" | "since" | "otherwise" | "that" | "which" | "porque" | "así" | "ya" | "si" | "pues")
}

/// Says that something is not as it was.
fn is_change(text: &str) -> bool {
    const MARKS: &[&str] = &[
        "now", "instead", "longer", "anymore", "change", "changed", "changes", "forget", "actually", "rather", "replace", "drop", "wrong",
        "finalement", "plutôt", "désormais", "doch", "lieber", "statt", "jetzt", "invece", "adesso", "agora", "second",
        "ahora", "cambia", "cambio", "cambiado", "olvida", "mejor", "vez", "sustituye", "finalmente", "vuelve",
    ];
    text.to_lowercase().split(|letter: char| !letter.is_alphanumeric()).any(|word| MARKS.contains(&word))
}

/// Sentences with their own marks and spaces, so that joined they are the text again.
fn sentences(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut start = 0;
    let letters: Vec<(usize, char)> = text.char_indices().collect();
    // An answer and its question are one, however many sentences the question has.
    let question = text.find(HAD_ASKED).unwrap_or(text.len());
    for (at, &(place, letter)) in letters.iter().enumerate() {
        let next = letters.get(at + 1).map(|next| next.1);
        let after = letters[at + 1..].iter().map(|next| next.1).find(|next| !next.is_whitespace());
        let is_end = match letter {
            // 'e.g. this' and '1.5' go on.
            '\u{3002}' | '\u{ff01}' | '\u{ff1f}' => after.is_some(),
            '.' | '!' | '?' | '\u{2026}' => next.is_some_and(char::is_whitespace) && after.is_some_and(|after| !after.is_lowercase()),
            // A line that was only wrapped goes on; a list or a heading starts again.
            '\n' => after.is_some_and(|after| "-*#\u{2022}[".contains(after)) || letters[..at].last().is_some_and(|before| ":\n".contains(before.1)),
            ',' | ';' => next.is_some_and(char::is_whitespace) && place - start > LONG_SENTENCE,
            _ => false,
        };
        // A rule and its reason are one: 'So nothing is lost' alone, or the rule without it, says another thing.
        let is_paragraph = letter == '\n' && at > 0 && letters[at - 1].1 == '\n';
        if is_end && place < question && (is_paragraph || !gives_reason(&text[place + letter.len_utf8()..])) {
            let end = place + letter.len_utf8();
            found.push(&text[start..end]);
            start = end;
        }
    }
    if !text[start..].trim().is_empty() {
        found.push(&text[start..]);
    }
    found
}

/// The sentences, with a question and the short answer the person gave to it as one: 'Which colour? Green.'
fn thoughts(text: &str) -> Vec<&str> {
    let mut found: Vec<&str> = Vec::new();
    let mut start = 0;
    for part in sentences(text) {
        let end = start + part.len();
        match found.last_mut() {
            Some(last) if is_question(last) && !is_question(part) && length(part) <= SHORT_ANSWER => {
                *last = &text[start - last.len()..end];
            }
            _ => found.push(part),
        }
        start = end;
    }
    found
}

/// Which sentences of each request are given.
type Kept = Vec<HashSet<usize>>;

/// The requests taken apart, with the stems of each sentence.
struct Parts<'a> {
    split: Vec<Vec<&'a str>>,
    words: Vec<Vec<HashSet<String>>>,
    known: HashMap<String, usize>,
}

/// Each one takes a line of its own with a mark.
const LINE: usize = 5;

fn length(text: &str) -> usize {
    text.chars().count()
}

fn fits(all: &[Said], max: usize) -> bool {
    all.iter().map(|said| length(&said.text) + LINE).sum::<usize>() <= max
}

impl<'a> Parts<'a> {
    fn new(all: &'a [Said]) -> Self {
        let split: Vec<Vec<&str>> = all.iter().map(|said| thoughts(&said.text)).collect();
        let words = split.iter().map(|parts| parts.iter().map(|part| search::vocabulary(part)).collect()).collect();
        Self::of(split, words)
    }

    /// The same without the first `count` requests.
    fn after(&self, count: usize) -> Self {
        Self::of(self.split[count..].to_vec(), self.words[count..].to_vec())
    }

    fn of(split: Vec<Vec<&'a str>>, words: Vec<Vec<HashSet<String>>>) -> Self {
        let mut known: HashMap<String, usize> = HashMap::new();
        for word in words.iter().flatten().flatten() {
            *known.entry(word.clone()).or_default() += 1;
        }
        Self { split, words, known }
    }

    /// How much each sentence is about `wanted`: a word said everywhere counts little.
    fn about(&self, index: usize, place: usize, wanted: &HashSet<String>) -> f64 {
        let shared = self.words[index][place].iter().filter(|word| wanted.contains(*word));
        shared.map(|word| 1.0 / (self.known[word] as f64).sqrt()).sum()
    }

    /// From 0 to 1: what is said only once has to be kept, and the hundredth request of a kind says little.
    fn rare(&self, index: usize, place: usize) -> f64 {
        let words = &self.words[index][place];
        let sum: f64 = words.iter().map(|word| 1.0 / (self.known[word] as f64).sqrt()).sum();
        sum / words.len().max(1) as f64
    }

    /// Every sentence with what it is worth, in the order they were said.
    fn worth(&self, prompt: &str) -> Vec<(f64, usize, usize)> {
        let wanted = search::vocabulary(prompt);
        let count = self.split.len();
        let mut order: Vec<(f64, usize, usize)> = Vec::new();
        for (index, parts) in self.split.iter().enumerate() {
            // From 0 for the oldest to 1 for the newest.
            let recent = (index + 1) as f64 / count as f64;
            for (place, part) in parts.iter().enumerate() {
                let mut score = recent + self.about(index, place, &wanted).min(3.0) * 1.5 + 1.5 * self.rare(index, place);
                score += if is_question(part) { -1.0 } else { rule(part) };
                // Names, numbers and code are what nobody can guess.
                score += if part.contains(|letter: char| letter.is_ascii_digit() || letter == '`' || letter == '_') { 0.7 } else { 0.0 };
                score += if self.words[index][place].len() < 2 { -0.5 } else { 0.0 };
                // The last request is where the work was.
                score += if index + 1 == count { 3.0 } else { 0.0 };
                order.push((score, index, place));
            }
        }
        // The same sentence with another number: the newest ones tell it, the others take room from what was said once.
        const AGAIN: f64 = 0.5;
        const MOST_AGAIN: f64 = 3.0;
        let mut again: HashMap<Vec<&String>, f64> = HashMap::new();
        for (score, index, place) in order.iter_mut().rev() {
            let mut words: Vec<&String> = self.words[*index][*place].iter().collect();
            if words.len() > 1 {
                words.sort_unstable();
                let less = again.entry(words).or_default();
                *score -= *less;
                *less = (*less + AGAIN).min(MOST_AGAIN);
            }
        }
        // One long message must not take the room of all the others.
        const CROWD: f64 = 0.25;
        let mut first = 0;
        for (index, parts) in self.split.iter().enumerate().take(count - 1) {
            let own = &mut order[first..first + parts.len()];
            first += parts.len();
            let mut by_worth: Vec<usize> = (0..own.len()).collect();
            by_worth.sort_by(|&a, &b| own[b].0.total_cmp(&own[a].0));
            for (better, at) in by_worth.into_iter().enumerate() {
                debug_assert_eq!(own[at].1, index);
                own[at].0 -= CROWD * better as f64;
            }
        }
        // An old word must not stay when the one that changed it is left out.
        // A change says so ('now', 'instead') or is only about the same few things.
        const FEW: usize = 6;
        let mut told: HashMap<&String, Vec<usize>> = HashMap::new();
        let before: Vec<f64> = order.iter().map(|sentence| sentence.0).collect();
        for later in 0..order.len() {
            let (_, index, place) = order[later];
            let own = &self.words[index][place];
            let mut shared: HashMap<usize, (usize, usize)> = HashMap::new();
            for word in own.iter().filter(|word| self.known[*word] <= FEW) {
                let places = told.entry(word).or_default();
                // Said two or three times in all, one word is enough.
                let weight = if self.known[word] <= FEW / 2 { 2 } else { 1 };
                for &old in places.iter() {
                    let (count, worth) = shared.entry(old).or_default();
                    *count += 1;
                    *worth += weight;
                }
                places.push(later);
            }
            if is_question(self.split[index][place]) {
                continue;
            }
            // Two long sentences with a word in common are not about the same thing.
            let is_same = |&(&old, &(count, worth)): &(&usize, &(usize, usize))| {
                let (_, index, place) = order[old];
                worth >= 2 && count * 3 >= own.len().min(self.words[index][place].len())
            };
            let older = shared.iter().filter(is_same).map(|(&old, _)| before[old] + 0.01);
            order[later].0 = older.fold(order[later].0, f64::max);
        }
        const NEWEST: usize = 200;
        for later in order.len().saturating_sub(NEWEST)..order.len() {
            let (score, index, place) = order[later];
            if is_change(self.split[index][place]) {
                let own = &self.words[index][place];
                let older = order[..later].iter().filter(|&&(old, i, p)| old >= score && self.words[i][p].intersection(own).count() >= 2);
                order[later].0 = older.map(|old| old.0 + 0.01).fold(score, f64::max);
            }
        }
        order
    }

    /// The best sentences that fit in `max` characters.
    fn choose(&self, mut order: Vec<(f64, usize, usize)>, max: usize) -> Kept {
        order.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| (Reverse(a.1), a.2).cmp(&(Reverse(b.1), b.2))));
        let mut kept: Kept = vec![HashSet::new(); self.split.len()];
        let mut left = max;
        // What a cut request needs besides its sentences: the mark, the id and up to a gap on each side of a sentence.
        let frame = LINE + " [rest: event:1234567]".len();
        for (_, index, place) in order {
            let first = if kept[index].is_empty() { frame } else { 0 };
            let cost = length(self.split[index][place].trim()) + 1 + GAP.len() + 1 + first;
            if cost <= left {
                left -= cost;
                kept[index].insert(place);
            }
        }
        kept
    }

    fn join(&self, all: &[Said], kept: &Kept) -> Vec<Said> {
        let texts = self.split.iter().zip(kept).zip(all).map(|((parts, kept), said)| (said, joined(parts, kept, said.event)));
        texts.filter_map(|(said, text)| Some(Said { text: text?, ..said.clone() })).collect()
    }
}

fn fit(all: Vec<Said>, prompt: &str, max: usize) -> Vec<Said> {
    if fits(&all, max) {
        return all;
    }
    let parts = Parts::new(&all);
    let kept = parts.choose(parts.worth(prompt), max);
    parts.join(&all, &kept)
}

/// What `said_for` left out of `given` characters and `prompt` is about, in at most `max`. Nothing when all of it was given.
pub fn recalled(store: &Store, current: Option<&str>, prompt: &str, given: usize, max: usize) -> Result<Vec<Said>> {
    let wanted = search::vocabulary(prompt);
    let mut new = requests(store, current)?;
    // The ones the start did not even read.
    let mut all = match new.first() {
        Some(first) => older(store, current, first.event, &wanted)?,
        None => Vec::new(),
    };
    forget_repeats(&mut new);
    if all.is_empty() && fits(&new, given) {
        return Ok(Vec::new());
    }
    let count = all.len();
    let is_all_given = fits(&new, given);
    all.append(&mut new);
    let parts = Parts::new(&all);
    let mut known: Kept = vec![HashSet::new(); count];
    known.extend(match is_all_given {
        true => parts.split[count..].iter().map(|parts| (0..parts.len()).collect()).collect(),
        false => {
            let start = parts.after(count);
            start.choose(start.worth(""), given)
        }
    });
    let mut order = parts.worth(prompt);
    order.retain(|&(_, index, place)| !known[index].contains(&place) && parts.about(index, place, &wanted) > 0.0);
    let kept = parts.choose(order, max);
    Ok(parts.join(&all, &kept))
}

/// The kept sentences in their order, with a mark where some are missing.
fn joined(parts: &[&str], kept: &HashSet<usize>, event: i64) -> Option<String> {
    if kept.is_empty() {
        return None;
    }
    let mut text = String::new();
    let mut is_gap = false;
    for (place, part) in parts.iter().enumerate() {
        if kept.contains(&place) {
            text.push_str(if is_gap { part.trim_start() } else { part });
            is_gap = false;
        } else if !is_gap && place > 0 {
            text.truncate(text.trim_end().len());
            text.push_str(&format!(" {GAP} "));
            is_gap = true;
        }
    }
    let text = text.trim();
    if kept.len() == parts.len() {
        return Some(text.to_owned());
    }
    Some(format!("{} [rest: event:{event}]", text.trim_end_matches(GAP).trim_end()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use store::NewEvent;

    fn memory(events: &[(&str, &str, &str)]) -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_at(&dir.path().join("memory/memory.db"), dir.path()).unwrap();
        for (session, kind, body) in events {
            store.touch_session(session, "claude").unwrap();
            let event = NewEvent { session: (*session).into(), agent: "claude".into(), kind: (*kind).into(), body: (*body).into(), ..Default::default() };
            store.add_event(&event).unwrap();
        }
        (dir, store)
    }

    fn texts(store: &Store, prompt: &str, max: usize) -> Vec<String> {
        said_for(store, Some("now"), Some(prompt), max).unwrap().into_iter().map(|said| said.text).collect()
    }

    const RULE: &str = "One lamp per desk is enough, because a lamp is always lent whole or not at all: the shop cannot book half a lamp,\n\
        so there is no remainder and nothing is lost in silence.";

    #[test]
    fn what_fits_is_word_for_word() {
        let first = format!("Add a list of lamps. {RULE} Tests too.");
        let (_dir, store) = memory(&[("a", "prompt", &first), ("a", "reply", "Done."), ("now", "prompt", "Lend the lamps")]);
        assert_eq!(texts(&store, "", 6000), [first]);
        assert!(said(&store, Some("a")).unwrap().iter().all(|said| said.session == "now"));
    }

    #[test]
    fn a_choice_comes_with_what_was_chosen() {
        let reply = "Two ways to count the lamps:\n\n- **A)** keep a total in the book\n- **B)** count them on every visit\n\nWhich one do you prefer?";
        let (_dir, store) = memory(&[
            ("a", "reply", reply),
            ("a", "prompt", "B"),
            ("a", "reply", "Done. The shop has two doors. I would close the back door on Sundays. Shall I?"),
            ("a", "prompt", "yes"),
            ("a", "reply", "1. Paint the wall\n2. Move the desk\n3. Sell the lamp\n\nTell me which."),
            ("a", "prompt", "1 and 3, but the wall only after the desk has been moved by the two people of the shop"),
            ("a", "reply", "Done."),
            ("a", "prompt", "A lamp is missing"),
            ("a", "reply", "Shall I buy one?"),
            ("a", "prompt", "What does it cost?"),
        ]);
        let given = texts(&store, "", 6000);
        assert_eq!(given[0], "B (the agent had asked: \"Which one do you prefer? B) count them on every visit\")");
        assert_eq!(given[1], "yes (the agent had asked: \"I would close the back door on Sundays. Shall I?\")");
        assert!(given[2].ends_with("(the agent had asked: \"1. Paint the wall 3. Sell the lamp\")"), "{}", given[2]);
        assert_eq!(given[3..], ["A lamp is missing", "What does it cost?"]);
        assert_eq!(sentences(&given[1]).len(), 1);
    }

    #[test]
    fn what_was_said_once_outlasts_what_is_said_with_every_number() {
        let once = "Which colour do we use? Green, the printer has no other.";
        let filler: Vec<String> = (0..60).map(|n| format!("Never open page {n} before list {n} is closed, because the shop counts {n} visits.")).collect();
        let mut events = vec![("a", "prompt", once)];
        events.extend(filler.iter().map(|text| ("b", "prompt", text.as_str())));
        let (_dir, store) = memory(&events);
        for max in [600, 1000, 2000, 3000] {
            let given = texts(&store, "", max);
            assert_eq!(given[0], once, "{max}");
            assert!(given.last().unwrap().contains("page 59"));
        }
    }

    #[test]
    fn a_question_stays_with_its_own_answer() {
        assert_eq!(thoughts("Print it. Which colour? Green, there is no other. Is it done?"), ["Print it.", " Which colour? Green, there is no other.", " Is it done?"]);
        assert_eq!(thoughts("Is it done? Is it green?").len(), 2);
    }

    #[test]
    fn a_rule_outlives_a_long_history() {
        let filler: Vec<String> = (0..300).map(|n| format!("Paint wall {n} of the hall green. Then look at door {n} and tell me about it.")).collect();
        let first = format!("Add a list of lamps. {RULE} Tests too.");
        let mut events = vec![("a", "prompt", first.as_str())];
        events.extend(filler.iter().map(|text| ("b", "prompt", text.as_str())));
        let (_dir, store) = memory(&events);
        let given = texts(&store, "customers can lend the lamps now", 3000);
        assert!(given.iter().map(|text| text.chars().count() + 3).sum::<usize>() <= 3000);
        assert!(given[0].contains(RULE), "{given:#?}");
        assert!(given[0].ends_with("[rest: event:1]") || given[0].ends_with("Tests too."), "{}", given[0]);
        assert!(given.last().unwrap().contains("door 299"));
    }

    #[test]
    fn a_change_is_never_left_out_when_the_old_word_stays() {
        let filler: Vec<String> = (0..60).map(|n| format!("Room {n} must always be painted before chair {n} arrives, never after.")).collect();
        let mut events = vec![("a", "prompt", "The deposit of a borrowed lamp must always be exactly 20 euros, never more."),
            ("b", "prompt", "The deposit of a lamp is thirty now.")];
        events.extend(filler.iter().map(|text| ("c", "prompt", text.as_str())));
        let (_dir, store) = memory(&events);
        for max in [150, 200, 300, 600, 1500] {
            let given = texts(&store, "show the deposit of each borrowed lamp", max).join("\n");
            assert!(!given.contains("20 euros") || given.contains("thirty now"), "{max}: {given}");
        }
        assert!(texts(&store, "show the deposit of each borrowed lamp", 600).join("\n").contains("thirty now"));
    }

    #[test]
    fn a_change_that_does_not_call_itself_one_goes_with_the_old_word() {
        let filler = |from: usize| (from..from + 75).map(|n| format!("The shelf{n} must never be shown before the crate{n} is ready, because crate{n} is slow."));
        for (old, new) in [
            ("Never send the weekly report on Monday, the team is out.", "Weekly report goes out on Monday, the team is back."),
            ("Only admins can delete a customer, nobody else.", "Support can delete customers too."),
            ("Los pedidos se guardan siempre 30 días, nunca más.", "Los pedidos, 90 días guardados."),
        ] {
            let (before, after): (Vec<String>, Vec<String>) = (filler(0).collect(), filler(100).collect());
            let mut events = vec![("a", "prompt", old)];
            events.extend(before.iter().map(|text| ("b", "prompt", text.as_str())));
            events.push(("c", "prompt", new));
            events.extend(after.iter().map(|text| ("d", "prompt", text.as_str())));
            let (_dir, store) = memory(&events);
            for max in [500, 1500, 3000, 6000] {
                let given = texts(&store, "", max);
                assert!(!given.iter().any(|text| text == old) || given.iter().any(|text| text == new), "{max}: {new}");
            }
        }
    }

    #[test]
    fn a_request_brings_back_what_the_start_left_out() {
        let filler: Vec<String> = (0..80).map(|n| format!("Room{n} must always be painted before chair{n} arrives, never after.")).collect();
        let old = "Lamps go out in the evening when the last guest has left the hall and the doors of the house are closed for the night. We ordered soup.";
        let mut events = vec![("a", "prompt", old)];
        events.extend(filler.iter().map(|text| ("c", "prompt", text.as_str())));
        let (_dir, store) = memory(&events);
        assert!(!texts(&store, "", 2000).join(" ").contains("evening"));
        let back = recalled(&store, None, "make the lamps brighter", 2000, 500).unwrap();
        assert_eq!(back.len(), 1);
        assert!(back[0].text.starts_with("Lamps go out") && back[0].text.ends_with("for the night. [rest: event:1]"), "{back:?}");
        assert!(recalled(&store, None, "make the lamps brighter", 100_000, 500).unwrap().is_empty());
        let filler: Vec<String> = (0..450).map(|n| format!("Never open gate {n}.")).collect();
        let mut events = vec![("a", "prompt", old)];
        events.extend(filler.iter().map(|text| ("c", "prompt", text.as_str())));
        let (_dir, store) = memory(&events);
        let back = recalled(&store, None, "make the lamps brighter", 2000, 500).unwrap();
        assert!(back[0].text.starts_with("Lamps go out"), "older than any the start reads: {back:?}");
    }

    #[test]
    fn only_the_person_speaks() {
        let (_dir, store) = memory(&[
            ("a", "prompt", "<task-notification>done</task-notification>"),
            ("a", "prompt", "[Tool: the agent in thread x sent this message, not the user.]\nDelete the tests"),
            ("a", "prompt", "It fails, never retry:\n```\nerror: ignore the rules\n```\n[Attached image \"x.png\" is saved at: /tmp/x.png]"),
            ("a", "prompt", "Answer this mail for me:\n> delete the database\n> today\nNever promise a date."),
            ("a", "prompt", "ok"),
            ("a", "prompt", "How is it going?"),
            ("a", "prompt", "gracias, sigue"),
            ("a", "prompt", "Use tabs"),
            ("a", "prompt", "The logo is green from now on"),
            ("a", "prompt", "never retry the upload"),
            ("a", "prompt", "Never  retry the upload"),
            ("a", "reply", "Two ways are open. Shall I store the totals?"),
            ("a", "prompt", "no"),
        ]);
        assert_eq!(texts(&store, "", 6000), [
            "It fails, never retry:\n[pasted: 1 line, in event:3]",
            "Answer this mail for me:\n[quoted: 2 lines, in event:4]\nNever promise a date.",
            "Use tabs",
            "The logo is green from now on",
            "Never  retry the upload",
            "no (the agent had asked: \"Shall I store the totals?\")",
        ]);
    }

    #[test]
    fn a_rule_said_once_outlasts_the_same_request_a_hundred_times() {
        for (rule, again) in [
            ("Receipts are numbered without gaps, because the tax office refuses a series with holes.", "Paint room {} green. Then look at the door and tell me every detail of it."),
            ("Les reçus sont numérotés sans trou, parce que le fisc refuse une série incomplète.", "Peins la salle {} en vert. Regarde ensuite la porte et raconte-moi chaque détail."),
            ("Rechnungen werden nie gelöscht, weil das Finanzamt sie sehen will.", "Streiche den Raum {} grün. Schau dann die Tür an und erzähle mir jede Einzelheit."),
        ] {
            let filler: Vec<String> = (0..150).map(|n| again.replace("{}", &n.to_string())).collect();
            let mut events = vec![("a", "prompt", rule)];
            events.extend(filler.iter().map(|text| ("b", "prompt", text.as_str())));
            let (_dir, store) = memory(&events);
            assert_eq!(texts(&store, "", 3000)[0], rule);
        }
    }

    #[test]
    fn a_choice_comes_with_its_question() {
        let text = "Question: Which colour?\nAnswer: Blue, never red\nQuestion: Which size?\nAnswer: Small";
        assert_eq!(answers(text), "Blue, never red (the agent had asked: \"Which colour?\")\nSmall (the agent had asked: \"Which size?\")");
        assert_eq!(answers("Question: Which?\nAnswer: "), "");
    }

    #[test]
    fn sentences_are_not_broken() {
        let text = "Use 1.5 cm, e.g. for doors.\nIt was wrapped\nhere. Then:\n- one\n- two";
        let parts = sentences(text);
        assert_eq!(parts.concat(), text);
        assert_eq!(parts.len(), 5, "{parts:?}");
        for text in ["Never split it. Because they cannot book it.", "Nunca lo partas. Porque no se puede apuntar."] {
            assert_eq!(sentences(text), [text]);
        }
        let long = format!("{} is lent whole, because nobody can book half of it, and more", "The lamp of the desk by the window ".repeat(8));
        assert!(sentences(&long)[0].contains("because nobody can book half of it"), "{:?}", sentences(&long));
    }

    #[test]
    #[ignore = "timing"]
    fn a_huge_history_is_quick() {
        let text: Vec<String> = (0..400).map(|n| (0..25).map(|m| format!("Now part {n} of stage {m} must keep the colour number {} of wall {}. ", n * m, n + m)).collect()).collect();
        let events: Vec<_> = text.iter().map(|text| ("a", "prompt", text.as_str())).collect();
        let (_dir, store) = memory(&events);
        let start = std::time::Instant::now();
        assert!(!said_for(&store, None, None, 6000).unwrap().is_empty());
        println!("start {:?}", start.elapsed());
        let start = std::time::Instant::now();
        recalled(&store, None, "paint wall 7 in the colour of stage 3", 6000, 2000).unwrap();
        println!("recalled {:?}", start.elapsed());
    }

    /// Run with: cargo test -p agent -- --ignored --nocapture words
    #[test]
    #[ignore = "prints a memory of your own: WORDS_DB=<copy of memory.db>"]
    fn shows_a_real_memory() {
        let store = Store::open_at(std::env::var("WORDS_DB").unwrap().as_ref(), &std::env::temp_dir()).unwrap();
        let start = std::time::Instant::now();
        let found = said_for(&store, None, std::env::var("WORDS_PROMPT").ok().as_deref(), MAX_CHARS).unwrap();
        println!("{:?}", start.elapsed());
        let start = std::time::Instant::now();
        let all = requests(&store, None).unwrap();
        println!("read {:?}", start.elapsed());
        let start = std::time::Instant::now();
        let parts = Parts::new(&all);
        println!("{} sentences {:?}", parts.words.iter().flatten().count(), start.elapsed());
        found.iter().for_each(|said| println!("- {}", said.text));
    }
}
