//! Hides the text of strings and comments, where sample code would look like the code of the file.
//! Every hidden byte becomes a space, so positions and lines stay the same.

struct Mask<'a> {
    bytes: &'a [u8],
    out: Vec<u8>,
}

impl<'a> Mask<'a> {
    fn new(text: &'a str) -> Self {
        Self { bytes: text.as_bytes(), out: text.as_bytes().to_vec() }
    }

    fn starts(&self, at: usize, mark: &[u8]) -> bool {
        self.bytes[at..].starts_with(mark)
    }

    /// Hides from `from` to `to` and returns where to carry on.
    fn hide(&mut self, from: usize, to: usize) -> usize {
        let to = to.min(self.bytes.len());
        self.out[from..to].iter_mut().filter(|byte| **byte != b'\n').for_each(|byte| *byte = b' ');
        to
    }

    fn line_end(&self, at: usize) -> usize {
        self.bytes[at..].iter().position(|byte| *byte == b'\n').map_or(self.bytes.len(), |end| at + end)
    }

    /// The end of a string whose text starts at `at` and that closes with `close`.
    fn string_end(&self, mut at: usize, close: &[u8], escapes: bool) -> usize {
        while at < self.bytes.len() {
            if escapes && self.bytes[at] == b'\\' {
                at += 2;
            } else if self.starts(at, close) {
                return at + close.len();
            } else {
                at += 1;
            }
        }
        self.bytes.len()
    }

    fn finish(self) -> String {
        String::from_utf8(self.out).unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
    }
}

pub fn rust(text: &str) -> String {
    let mut mask = Mask::new(text);
    let mut at = 0;
    while at < mask.bytes.len() {
        at = match mask.bytes[at] {
            b'/' if mask.starts(at, b"//") => mask.hide(at, mask.line_end(at)),
            b'/' if mask.starts(at, b"/*") => {
                let (mut end, mut depth) = (at + 2, 1);
                while end < mask.bytes.len() && depth > 0 {
                    let step = if mask.starts(end, b"/*") { 1 } else if mask.starts(end, b"*/") { -1 } else { 0 };
                    depth += step;
                    end += if step == 0 { 1 } else { 2 };
                }
                mask.hide(at, end)
            }
            b'"' => mask.hide(at, mask.string_end(at + 1, b"\"", true)),
            b'r' if at == 0 || !is_word(mask.bytes[at - 1]) || (mask.bytes[at - 1] == b'b' && (at < 2 || !is_word(mask.bytes[at - 2]))) => {
                let hashes = mask.bytes[at + 1..].iter().take_while(|byte| **byte == b'#').count();
                if mask.bytes.get(at + 1 + hashes) == Some(&b'"') {
                    let close = [&b"\""[..], &vec![b'#'; hashes]].concat();
                    mask.hide(at, mask.string_end(at + 2 + hashes, &close, false))
                } else {
                    at + 1
                }
            }
            b'\'' => {
                // A character, not a lifetime: '"', '\'' or '{'.
                let end = if mask.bytes.get(at + 1) == Some(&b'\\') {
                    Some(mask.string_end(at + 1, b"'", true))
                } else {
                    text[at + 1..].chars().next().map(|letter| at + 1 + letter.len_utf8()).filter(|end| mask.bytes.get(*end) == Some(&b'\'')).map(|end| end + 1)
                };
                match end {
                    Some(end) => mask.hide(at, end),
                    None => at + 1,
                }
            }
            _ => at + 1,
        };
    }
    mask.finish()
}

pub fn python(text: &str) -> String {
    let mut mask = Mask::new(text);
    let mut at = 0;
    while at < mask.bytes.len() {
        at = match mask.bytes[at] {
            b'#' => mask.hide(at, mask.line_end(at)),
            quote @ (b'"' | b'\'') => {
                if mask.starts(at, &[quote; 3]) {
                    mask.hide(at, mask.string_end(at + 3, &[quote; 3], true))
                } else {
                    // An open quote ends with its line, so a slip does not hide the rest of the file.
                    let end = mask.string_end(at + 1, &[quote], true);
                    let line = mask.line_end(at);
                    let continued = line > 0 && mask.bytes[line - 1] == b'\\';
                    mask.hide(at, if continued { end } else { end.min(line) }).max(at + 1)
                }
            }
            _ => at + 1,
        };
    }
    mask.finish()
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_strings_and_comments_only() {
        let text = "a::b(\"c::d \\\" é\"); // e::f\nlet x = '\"'; g::h::<'a>(r#\"i::\"j\"#); /* k /* l */ */ m::n";
        let hidden = rust(text);
        assert_eq!(hidden.len(), text.len());
        for kept in ["a::b(", "g::h::<'a>(", "m::n"] {
            assert!(hidden.contains(kept), "{hidden}");
        }
        for gone in ["c::d", "e::f", "i::", "j", "k", "l "] {
            assert!(!hidden.replace("let ", "").contains(gone), "{gone}: {hidden}");
        }
    }

    #[test]
    fn hides_python_strings() {
        let hidden = python("import a\n'''\nimport b\n'''\nx = 'it\\'s'  # import c\nimport d\ny = 'open\nimport e\n");
        for (name, kept) in [("a", true), ("b", false), ("c", false), ("d", true), ("e", true)] {
            assert_eq!(hidden.contains(&format!("import {name}")), kept, "{name}: {hidden}");
        }
    }

    #[test]
    fn odd_text_does_no_harm() {
        for text in ["\"", "'", "r#\"", "b'\\", "'\\", "/*", "r", "é'é'", "\"\\", "'''", "''", "/"] {
            assert_eq!((rust(text).len(), python(text).len()), (text.len(), text.len()), "{text}");
        }
    }
}
