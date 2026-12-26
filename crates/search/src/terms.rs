//! Turns a prompt in English or Spanish into the words the project may use for it.

use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

const LEXICON: &str = include_str!("lexicon.txt");

/// Words that say nothing about the subject, already without accents.
const STOP: &str = "a an the and or but if then so to of in on at by for from with without into onto as is are was \
were be been being am do does did done doing have has had having i you he she it we they me my your our their its his \
her them us this that these those there here what which who whom whose when where why how not no yes can could should \
would will shall may might must about after again before between both each every few more most much many other some \
such only own same than too very just also now still even ever never always please thanks thank ok okay hi hello hey \
good great nice perfect cool right wrong well let lets get gets got go going goes want need needs like looks look sure \
think know see say tell try trying keep up down out off over under all any because while during one two first last \
next old new often instead while thing things something anything everything lot bit really maybe seems s t re ve ll d m \
el la los las lo un una unos unas y e o u ni de del al a en con sin por para como que quien cual cuales cuando donde \
porque pero si no es son era eran ser soy eres somos esta estan estaba este estos estas esto ese esa esos esas eso \
aquel aquella ha han he hemos haber hay habia fue fueron yo tu el ella ellos nosotros me te se le les nos mi mis tus \
su sus nuestro nuestra muy mas menos mucho mucha muchos muchas poco poca todo toda todos todas otro otra otros otras \
ya aun todavia tambien tampoco solo asi aqui ahi alli ahora luego antes despues siempre nunca nada algo alguien cada \
hola gracias vale bien mal bueno buena buenos buenas dias tardes noches perfecto genial favor quiero quieres queremos \
necesito puede puedes puedo pueden podemos debe deben hace haz hazlo hacer hagas sigue seguir continua dale venga claro \
sale salen va van voy vamos ir ver veo mira creo opinas parece cosa cosas demasiado desde hasta entre sobre segun uno \
dos primero primera ultimo ultima mismo misma estaba estabas estaban estuve estamos estas cuanto cuanta cuantos cuantas";

/// Words about the act of working. They help ranking a little but never justify an answer.
const WEAK: &str = "fix fixes fixed add adds added make makes create creates change changes changed update updates \
updated improve remove delete move rename refactor implement write read run runs check use using used show shows start \
stop open close set put work works working fail fails failed failing break breaks broken issue problem bug error errors \
code file files project app function test tests commit push continue handle support increase reduce better right \
arregla arreglar arreglalo corrige corregir anade anadir agrega agregar crea crear cambia cambiar cambio actualiza \
mejora mejorar quita quitar borra borrar elimina eliminar mueve mover pon poner usa usar escribe escribir funciona \
funcionan falla fallan fallo fallos problema problemas roto rota archivo archivos codigo proyecto prueba pruebas \
revisa revisar comprueba comprobar abre abrir cierra cerrar muestra mostrar llegan llega nuevo nueva numero version \
trabajo tarea final";

/// What a short word may end in and still be the same: 'tax' and 'taxes', 'pay' and 'payment'.
const ENDS: [&str; 5] = ["s", "es", "ing", "ment", "ments"];

/// Shortest root taken to mean the same in both languages.
const COGNATE: usize = 5;

#[derive(Debug, Clone)]
pub struct Concept {
    /// The word as typed, folded.
    pub word: String,
    /// Stems to look for: the word itself and its translations.
    pub stems: Vec<Stem>,
    pub weak: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stem {
    pub text: String,
    /// Short words only match whole.
    pub prefix: bool,
}

impl Stem {
    pub fn new(word: &str) -> Self {
        let text = stem(word);
        let prefix = text.len() > 3;
        Self {
            text: if prefix { text } else { word.to_owned() },
            prefix,
        }
    }

    pub fn matches(&self, word: &str) -> bool {
        if self.prefix {
            word.starts_with(&self.text)
        } else {
            word.strip_prefix(&self.text).is_some_and(|end| end.is_empty() || ENDS.contains(&end))
        }
    }

    pub fn query(&self) -> String {
        if self.prefix {
            format!("\"{}\"*", self.text)
        } else {
            ENDS.iter().fold(format!("\"{}\"", self.text), |query, end| format!("{query} OR \"{}{end}\"", self.text))
        }
    }
}

pub fn fold(text: &str) -> String {
    text.chars()
        .map(|letter| match letter {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            // The case stays, or 'SESIÓN' would be taken apart as if it were camelCase.
            'Á' | 'À' | 'Ä' | 'Â' | 'Ã' | 'Å' => 'A',
            'É' | 'È' | 'Ë' | 'Ê' => 'E',
            'Í' | 'Ì' | 'Ï' | 'Î' => 'I',
            'Ó' | 'Ò' | 'Ö' | 'Ô' | 'Õ' => 'O',
            'Ú' | 'Ù' | 'Ü' | 'Û' => 'U',
            'Ñ' => 'N',
            'Ç' => 'C',
            other => other,
        })
        // Combining accents, as in text typed on some systems.
        .filter(|letter| !('\u{300}'..='\u{36f}').contains(letter))
        .collect()
}

/// Folded lowercase words, with camelCase taken apart.
pub fn words(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut word = String::new();
    let mut previous_lower = false;
    for letter in fold(text).chars() {
        let boundary = letter.is_uppercase() && previous_lower;
        if (boundary || !letter.is_alphanumeric()) && !word.is_empty() {
            found.push(std::mem::take(&mut word));
        }
        if letter.is_alphanumeric() {
            word.extend(letter.to_lowercase());
        }
        previous_lower = letter.is_lowercase() || letter.is_numeric();
    }
    if !word.is_empty() {
        found.push(word);
    }
    found
}

fn stem(word: &str) -> String {
    let long = |rest: &&str| rest.len() >= 4;
    let cut = |suffix: &str| word.strip_suffix(suffix).filter(long);
    if let Some(rest) = word.strip_suffix("ies").filter(|rest| rest.len() >= 3) {
        return rest.to_owned();
    }
    // connection, selection: the verb is what the code tends to say.
    if let Some(rest) = word.strip_suffix("ions").or_else(|| word.strip_suffix("ion")).filter(long)
        && rest.ends_with("ct")
    {
        return rest.to_owned();
    }
    for suffix in ["ations", "ation", "ating", "ated", "ings", "ing", "ment", "ments", "ed", "es", "s"] {
        if let Some(rest) = cut(suffix) {
            if suffix == "s" && rest.ends_with('s') {
                break;
            }
            let bytes = rest.as_bytes();
            let doubled = bytes.len() > 4
                && bytes[bytes.len() - 1] == bytes[bytes.len() - 2]
                && matches!(suffix, "ing" | "ings" | "ed");
            return rest[..rest.len() - usize::from(doubled)].to_owned();
        }
    }
    if let Some(rest) = word.strip_suffix(['e', 'y']).filter(|rest| rest.len() >= 4) {
        return rest.to_owned();
    }
    word.to_owned()
}

fn spanish_stem(word: &str) -> &str {
    let mut rest = word;
    for suffix in [
        "ciones", "cion", "iendo", "ando", "aron", "ados", "adas", "idos", "idas", "ado", "ada", "ido",
        "ida", "amos", "emos", "ar", "er", "ir", "an", "en", "es", "as", "os", "a", "e", "o", "s",
    ] {
        if let Some(cut) = word.strip_suffix(suffix).filter(|cut| cut.len() >= 3) {
            rest = cut;
            break;
        }
    }
    rest
}

struct Lexicon {
    exact: HashMap<&'static str, Vec<&'static str>>,
    stems: HashMap<&'static str, Vec<&'static str>>,
    english: HashSet<&'static str>,
}

fn lexicon() -> &'static Lexicon {
    static CELL: OnceLock<Lexicon> = OnceLock::new();
    CELL.get_or_init(|| {
        let mut lexicon = Lexicon {
            exact: HashMap::new(),
            stems: HashMap::new(),
            english: HashSet::new(),
        };
        for line in LEXICON.lines() {
            let mut parts = line.split_whitespace();
            let Some(spanish) = parts.next() else { continue };
            let english: Vec<_> = parts.collect();
            lexicon.english.extend(&english);
            lexicon
                .stems
                .entry(spanish_stem(spanish))
                .or_insert_with(|| english.clone());
            lexicon.exact.insert(spanish, english);
        }
        lexicon
    })
}

fn translate(word: &str) -> Option<&'static [&'static str]> {
    let lexicon = lexicon();
    if let Some(found) = lexicon.exact.get(word) {
        return Some(found);
    }
    let singular = word.strip_suffix('s').unwrap_or(word);
    if let Some(found) = lexicon.exact.get(singular) {
        return Some(found);
    }
    // 'page' and 'date' would otherwise be read as 'pago' and 'dato'.
    if lexicon.english.contains(word) || lexicon.english.contains(singular) {
        return None;
    }
    lexicon.stems.get(spanish_stem(word)).map(Vec::as_slice)
}

fn set(cell: &'static OnceLock<HashSet<&'static str>>, list: &'static str) -> &'static HashSet<&'static str> {
    cell.get_or_init(|| list.split_whitespace().collect())
}

pub fn concepts(text: &str, max: usize) -> Vec<Concept> {
    static STOP_SET: OnceLock<HashSet<&str>> = OnceLock::new();
    static WEAK_SET: OnceLock<HashSet<&str>> = OnceLock::new();
    let (stop, weak) = (set(&STOP_SET, STOP), set(&WEAK_SET, WEAK));
    let mut found: Vec<Concept> = Vec::new();
    for word in words(text) {
        if word.chars().count() < 2 || stop.contains(word.as_str()) || word.len() > 40 {
            continue;
        }
        if word.chars().all(|letter| letter.is_ascii_digit()) && word.len() < 3 {
            continue;
        }
        let mut stems = vec![Stem::new(&word)];
        let translated = translate(&word);
        for english in translated.unwrap_or_default() {
            let stem = Stem::new(english);
            if !stems.contains(&stem) {
                stems.push(stem);
            }
        }
        // Many words share their root in both languages: calibran, calibrate.
        let root = spanish_stem(&word);
        if translated.is_none() && root.len() >= COGNATE && root.len() < stems[0].text.len() {
            stems.push(Stem { text: root.to_owned(), prefix: true });
        }
        if found.iter().any(|other| other.stems.iter().any(|stem| stems[0] == *stem)) {
            continue;
        }
        found.push(Concept {
            weak: weak.contains(word.as_str()),
            word,
            stems,
        });
        if found.len() == max {
            break;
        }
    }
    found
}

/// Every word as it is, for a search made only of words that `concepts` leaves out, such as 'how to' or '12'.
pub fn plain_concepts(text: &str, max: usize) -> Vec<Concept> {
    let mut found: Vec<Concept> = Vec::new();
    for word in words(text) {
        if found.len() < max && !found.iter().any(|other| other.word == word) {
            found.push(Concept { stems: vec![Stem { text: word.clone(), prefix: false }], word, weak: false });
        }
    }
    found
}

/// Stems of the words that carry the meaning of a text.
pub fn vocabulary(text: &str) -> HashSet<String> {
    static STOP_SET: OnceLock<HashSet<&str>> = OnceLock::new();
    let stop = set(&STOP_SET, STOP);
    words(text)
        .iter()
        .filter(|word| (4..=40).contains(&word.len()) && !stop.contains(word.as_str()))
        .filter(|word| word.chars().any(char::is_alphabetic))
        .map(|word| stem(word))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stems(text: &str) -> Vec<String> {
        concepts(text, 20)
            .into_iter()
            .flat_map(|concept| concept.stems)
            .map(|stem| stem.text)
            .collect()
    }

    #[test]
    fn translates_inflected_spanish() {
        assert!(stems("pagos").contains(&"pay".to_owned()) || stems("pagos").contains(&"payment".to_owned()));
        assert!(stems("las sesiones caducan").contains(&"session".to_owned()));
        assert!(stems("contraseñas").contains(&"password".to_owned()));
        assert!(stems("el botón").contains(&"button".to_owned()));
    }

    #[test]
    fn leaves_english_alone() {
        assert_eq!(stems("page"), ["page"]);
        assert_eq!(stems("date"), ["date"]);
    }

    #[test]
    fn shared_roots_match_across_languages() {
        let matches = |text: &str, word: &str| concepts(text, 20)[0].stems.iter().any(|stem| stem.matches(word));
        assert!(matches("calibran", "calibrate"));
        assert!(matches("alarmas", "alarm"));
        assert!(matches("connection", "connect"));
    }

    #[test]
    fn splits_identifiers() {
        assert_eq!(words("createCharge sesión_id"), ["create", "charge", "sesion", "id"]);
        assert_eq!(words("SESIÓN CONTRASEÑA Índice"), ["sesion", "contrasena", "indice"]);
    }

    #[test]
    fn short_words_match_their_plurals_and_nothing_longer() {
        let stem = Stem::new("tax");
        assert!(["tax", "taxes", "taxing"].iter().all(|word| stem.matches(word)) && !stem.matches("taxi"));
        assert!(Stem::new("pay").matches("payments"));
    }

    #[test]
    fn small_talk_has_no_concepts() {
        assert!(concepts("hola, ¿qué opinas?", 20).is_empty());
        assert!(concepts("fix it", 20).iter().all(|concept| concept.weak));
    }
}
