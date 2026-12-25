use anyhow::{Context, Result, bail};

/// The words after the command. Options can go anywhere; after `--` everything is text.
pub struct Args {
    words: Vec<String>,
    literal: Vec<String>,
}

impl Args {
    pub fn new(mut words: Vec<String>) -> Self {
        let mut literal = Vec::new();
        if let Some(end) = words.iter().position(|word| word == "--") {
            literal = words.split_off(end);
            literal.remove(0);
        }
        Self { words, literal }
    }

    pub fn flag(&mut self, name: &str) -> bool {
        let before = self.words.len();
        self.words.retain(|word| word != name);
        self.words.len() < before
    }

    /// Takes both `--name value` and `--name=value`.
    pub fn options(&mut self, name: &str) -> Result<Vec<String>> {
        let mut values = Vec::new();
        let joined = format!("{name}=");
        while let Some(at) = self.words.iter().position(|word| word == name || word.starts_with(&joined)) {
            let word = self.words.remove(at);
            if let Some(value) = word.strip_prefix(&joined) {
                values.push(value.to_owned());
                continue;
            }
            if at == self.words.len() {
                bail!("{name} needs a value");
            }
            values.push(self.words.remove(at));
        }
        Ok(values)
    }

    /// The last value wins.
    pub fn option(&mut self, name: &str) -> Result<Option<String>> {
        Ok(self.options(name)?.pop())
    }

    pub fn next_word(&mut self) -> Option<String> {
        let from = if self.words.is_empty() {
            &mut self.literal
        } else {
            &mut self.words
        };
        (!from.is_empty()).then(|| from.remove(0))
    }

    pub fn word(&mut self, what: &str) -> Result<String> {
        self.next_word().with_context(|| format!("missing {what}"))
    }

    /// Joins everything left. Call it after reading the options.
    pub fn text(mut self) -> Result<String> {
        self.reject_options()?;
        self.words.append(&mut self.literal);
        Ok(self.words.join(" "))
    }

    /// Everything left, one by one and as it was written.
    pub fn words(mut self) -> Vec<String> {
        self.words.append(&mut self.literal);
        self.words
    }

    pub fn finish(mut self) -> Result<()> {
        self.reject_options()?;
        match self.next_word() {
            Some(word) => bail!("unexpected '{word}'"),
            None => Ok(()),
        }
    }

    fn reject_options(&self) -> Result<()> {
        match self.words.iter().find(|word| word.starts_with("--")) {
            Some(word) => bail!("unknown option {word}"),
            None => Ok(()),
        }
    }
}

/// `--name=value` as two words, for the commands that read their own options.
pub fn split(words: Vec<String>) -> Vec<String> {
    let parts = |word: String| match word.split_once('=') {
        Some((name, value)) if name.starts_with("--") => vec![name.to_owned(), value.to_owned()],
        _ => vec![word],
    };
    words.into_iter().flat_map(parts).collect()
}

#[cfg(test)]
mod tests {
    use super::{Args, split};

    fn args(line: &str) -> Args {
        Args::new(line.split(' ').map(str::to_owned).collect())
    }

    #[test]
    fn options_go_anywhere() {
        let mut args = args("use --file a.rs tables --file b.rs -- --now");
        assert_eq!(args.options("--file").unwrap(), ["a.rs", "b.rs"]);
        assert_eq!(args.text().unwrap(), "use tables --now");
    }

    #[test]
    fn a_value_can_be_joined_with_an_equals_sign() {
        let mut args = args("--file=a=b.rs text --file c.rs --files=d");
        assert_eq!(args.options("--file").unwrap(), ["a=b.rs", "c.rs"]);
        assert!(args.text().is_err());
        let words = ["--project=a=b", "c=d"].map(str::to_owned).to_vec();
        assert_eq!(split(words), ["--project", "a=b", "c=d"]);
    }

    #[test]
    fn mistakes_are_reported() {
        assert!(args("text --file").options("--file").is_err());
        assert!(args("text --wrong").text().is_err());
        assert!(args("extra").finish().is_err());
    }
}
