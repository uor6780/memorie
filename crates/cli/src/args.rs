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

    pub fn options(&mut self, name: &str) -> Result<Vec<String>> {
        let mut values = Vec::new();
        while let Some(at) = self.words.iter().position(|word| word == name) {
            self.words.remove(at);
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

#[cfg(test)]
mod tests {
    use super::Args;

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
    fn mistakes_are_reported() {
        assert!(args("text --file").options("--file").is_err());
        assert!(args("text --wrong").text().is_err());
        assert!(args("extra").finish().is_err());
    }
}
