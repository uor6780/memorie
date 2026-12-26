//! Requests in the words people use, on two sample projects: the files brought, the wrong ones and the size.

use std::{collections::BTreeSet, fs, time::Duration};
use store::{NewEvent, NewNote, NewPurpose, Store};

const HOUR: i64 = 3_600_000;

struct Sample {
    _dir: tempfile::TempDir,
    store: Store,
}

impl Sample {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("p");
        let store = Store::open_at(&dir.path().join("db/memory.db"), &root).unwrap();
        let sample = Self { _dir: dir, store };
        // Too much for the project to be given whole.
        sample.write("archive/old.py", &"zzz = 1  # kept from long ago\n".repeat(900));
        for (path, text) in files {
            sample.write(path, text);
        }
        sample.wait(100 * HOUR);
        sample
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.store.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn sync(&self) {
        index::sync(&self.store, Duration::from_secs(60)).unwrap();
    }

    /// Moves everything so far into the past, also the times of the files.
    fn wait(&self, ms: i64) {
        let past = Duration::from_millis(ms as u64);
        for file in ignore::WalkBuilder::new(&self.store.root).build().flatten().filter(|file| file.path().is_file()) {
            let time = file.metadata().unwrap().modified().unwrap() - past;
            fs::File::options().write(true).open(file.path()).unwrap().set_modified(time).unwrap();
        }
        for (table, column) in [("events", "ts"), ("edits", "ts"), ("files", "last_change_ts")] {
            self.store.conn.execute(&format!("UPDATE {table} SET {column} = {column} - ?1"), [ms]).unwrap();
        }
        self.sync();
    }

    fn say(&self, session: &str, kind: &str, body: &str) {
        self.store.add_event(&NewEvent { session: session.into(), agent: "claude".into(), kind: kind.into(), title: body.into(), body: body.into(), ..NewEvent::default() }).unwrap();
    }

    fn chat(&self, session: &str, prompt: &str, files: &[&str], reply: &str) {
        self.say(session, "prompt", prompt);
        self.say(session, "tool", "$ ls");
        for path in files {
            let old = fs::read_to_string(self.store.root.join(path)).unwrap_or_default();
            self.write(path, &format!("{old}\n"));
            self.store.record_edit(session, "claude", path, None).unwrap();
        }
        self.sync();
        self.say(session, "reply", reply);
        self.wait(HOUR);
    }

    fn purpose(&self, subject: &str, purpose: &str) {
        self.store.set_purpose(&NewPurpose { subject: subject.into(), purpose: purpose.into(), keywords: Vec::new(), author: "claude".into() }).unwrap();
    }

    fn note(&self, text: &str, files: &[&str]) {
        let files = files.iter().map(|path| path.to_string()).collect();
        self.store.add_note(&NewNote { kind: "decision".into(), text: text.into(), files, ..Default::default() }).unwrap();
    }

    fn given(&self, prompt: &str) -> (BTreeSet<String>, usize) {
        let parts = gather::needed(&self.store, prompt, 9_000, 4).unwrap();
        let size = parts.iter().map(|part| part.chars().count()).sum();
        let paths = parts.iter().flat_map(|part| part.lines()).filter_map(|line| line.strip_prefix("== "));
        (paths.map(|line| line.split(" (").next().unwrap().to_owned()).collect(), size)
    }
}

/// A request, the files it cannot do without, and others that may come.
type Case<'a> = (&'a str, &'a [&'a str], &'a [&'a str]);

fn measure(name: &str, sample: &Sample, cases: &[Case]) -> (usize, usize, usize) {
    let (mut missing, mut wrong, mut size) = (0, 0, 0);
    for (prompt, needed, fine) in cases {
        let (given, chars) = sample.given(prompt);
        let miss: Vec<_> = needed.iter().filter(|path| !given.contains(**path)).collect();
        let bad: Vec<_> = given.iter().filter(|path| !needed.contains(&path.as_str()) && !fine.contains(&path.as_str())).collect();
        println!("{name} | {prompt} | right {}/{} | missing {miss:?} | wrong {bad:?} | {chars}", needed.len() - miss.len(), needed.len());
        missing += miss.len();
        wrong += bad.len();
        size += chars;
    }
    println!("{name} TOTAL missing {missing} wrong {wrong} chars {size}");
    (missing, wrong, size)
}

const GARDEN: &[(&str, &str)] = &[
    ("README.md", "# Garden\nSells plants and seeds by post.\n"),
    ("garden/__init__.py", ""),
    ("garden/cart.py", "\"\"\"What the customer has picked but not paid.\"\"\"\n\nclass Basket:\n    def add(self, item, count):\n        self.lines.append((item, count))\n\n    def total(self):\n        return sum(item.price * count for item, count in self.lines)\n"),
    ("garden/postage.py", "\"\"\"How much it costs to send a parcel, by weight and country.\"\"\"\n\nRATES = {'es': 450, 'fr': 700}\n\ndef quote(weight, country):\n    return RATES[country] * weight\n"),
    ("garden/vat.py", "\"\"\"Taxes of each country.\"\"\"\n\ndef rate(country):\n    return {'es': 21, 'fr': 20}[country]\n"),
    ("garden/pdfs.py", "\"\"\"Draws the invoice that goes with an order.\"\"\"\n\ndef draw(order):\n    return b'%PDF' + order.number.encode()\n"),
    ("garden/mailer.py", "\"\"\"Sends messages to customers.\"\"\"\n\ndef send(to, subject, body):\n    raise NotImplementedError\n"),
    ("garden/refunds.py", "\"\"\"Gives money back when plants arrive dead.\"\"\"\n\ndef give_back(order, reason):\n    order.refunded = True\n"),
    ("garden/auth.py", "\"\"\"Login with a link sent by mail.\"\"\"\n\ndef link(user):\n    return '/in/' + user.token\n"),
    ("garden/stockroom.py", "\"\"\"How many of each plant are left in the greenhouse.\"\"\"\n\ndef left(plant):\n    return 0\n"),
    ("garden/schema_generated.py", "# Code generated by garden-schema. DO NOT EDIT.\nPOSTAGE = {'type': 'object'}\nINVOICE = {'type': 'object'}\nCUSTOMER = {'type': 'object'}\n"),
    ("garden/locales/en.json", "{\"cart.empty\": \"Your basket is empty\", \"postage\": \"Postage\"}\n"),
    ("garden/locales/fr.json", "{\"cart.empty\": \"Votre panier est vide\", \"postage\": \"Frais de port\", \"invoice\": \"Facture\"}\n"),
    ("garden/locales/de.json", "{\"cart.empty\": \"Ihr Warenkorb ist leer\", \"postage\": \"Porto\", \"invoice\": \"Rechnung\"}\n"),
    ("tests/test_postage.py", "from garden.postage import quote\n\ndef test_spain():\n    assert quote(2, 'es') == 900\n"),
    ("tests/test_vat.py", "from garden.vat import rate\n\ndef test_spain():\n    assert rate('es') == 21\n"),
];

fn garden() -> Sample {
    let sample = Sample::new(GARDEN);
    for (path, purpose) in [
        ("garden/cart.py", "The shopping basket: what the customer picked and its total"),
        ("garden/postage.py", "Shipping costs by weight and country"),
        ("garden/vat.py", "Taxes of each country"),
        ("garden/pdfs.py", "Draws the invoice PDF of an order"),
        ("garden/refunds.py", "Money back for plants that arrive dead"),
        ("garden/auth.py", "Login by a link in a mail"),
    ] {
        sample.purpose(&format!("file:{path}"), purpose);
    }
    sample.note("Heavy boxes to the islands cost double", &["garden/postage.py"]);
    sample.chat("a", "Customers complain that the greenhouse count is wrong on Mondays", &["garden/stockroom.py"], "Fixed.");
    sample
}

const CLINIC: &[(&str, &str)] = &[
    ("README.md", "# Clinic\nAppointments for vets.\n"),
    ("package.json", "{\"scripts\": {\"test\": \"vitest\"}}\n"),
    ("src/calendar/slots.ts", "/** Free hours of each vet. */\nexport function freeSlots(vet: string, day: string): string[] {\n  return [];\n}\n"),
    ("src/calendar/week.ts", "import { freeSlots } from './slots';\n/** The week as the desk sees it. */\nexport function week(vet: string) {\n  return freeSlots(vet, 'mon');\n}\n"),
    ("src/reminders/sms.ts", "/** Text messages the day before a visit. */\nexport function remind(phone: string) {\n  return phone.length > 0;\n}\n"),
    ("src/pets/record.ts", "/** Medical history of an animal: vaccines and allergies. */\nexport interface PetRecord { vaccines: string[]; allergies: string[] }\n"),
    ("src/billing/charge.ts", "/** Takes the payment for a visit by card. */\nexport function charge(cents: number) {\n  return cents > 0;\n}\n"),
    ("src/session/guard.ts", "/** Keeps people without a password out. */\nexport function guard(password: string) {\n  return password !== '';\n}\n"),
    ("src/api/client.generated.ts", "/* eslint-disable */\n// @generated by openapi\nexport const paths = { charge: '/charge', vaccines: '/vaccines', reminders: '/reminders' };\n"),
    ("src/i18n/es.ts", "export default { charge: 'Cobrar', vaccines: 'Vacunas', reminders: 'Recordatorios' };\n"),
    ("src/i18n/it.ts", "export default { charge: 'Addebita', vaccines: 'Vaccini', reminders: 'Promemoria' };\n"),
];

fn clinic() -> Sample {
    let sample = Sample::new(CLINIC);
    for (path, purpose) in [
        ("src/calendar/slots.ts", "Works out the free hours of each vet"),
        ("src/reminders/sms.ts", "Sends a text message the day before a visit"),
        ("src/pets/record.ts", "Medical history of an animal, with vaccines and allergies"),
        ("src/billing/charge.ts", "Takes card payments"),
        ("src/session/guard.ts", "Checks the password at login"),
    ] {
        sample.purpose(&format!("file:{path}"), purpose);
    }
    sample.chat("a", "Owners want to rebook from their phone when the vet is ill", &["src/calendar/week.ts"], "Done.");
    sample
}

const LIBRARY: &[(&str, &str)] = &[
    ("Cargo.toml", "[package]\nname = \"library\"\n"),
    ("src/main.rs", "mod loans;\nmod members;\nmod shelves;\nmod fines;\nmod letters;\nfn main() {}\n"),
    ("src/loans.rs", "//! Books that people have at home.\npub fn lend(book: u32, member: u32) -> bool {\n    book > member\n}\n"),
    ("src/members.rs", "//! People with a card of the library.\npub fn join(name: &str) -> usize {\n    name.len()\n}\n"),
    ("src/shelves.rs", "//! Where each book stands.\npub fn place(book: u32) -> u32 {\n    book / 100\n}\n"),
    ("src/fines.rs", "//! What it costs to bring a book back late.\npub fn owed(days: u32) -> u32 {\n    days * 10\n}\n"),
    ("src/letters.rs", "//! Emails to the people who forgot.\npub fn write(name: &str) -> String {\n    name.into()\n}\n"),
    ("src/bindings.rs", "/* automatically generated by rust-bindgen */\npub const LATE_BOOK_EMAIL: u32 = 1;\npub const SHELF_LABEL: u32 = 2;\n"),
];

fn library() -> Sample {
    let sample = Sample::new(LIBRARY);
    for (path, purpose) in [
        ("src/loans.rs", "Which member has which book at home, and until when"),
        ("src/members.rs", "Sign-up of readers and their cards"),
        ("src/shelves.rs", "Finds the shelf where a book stands"),
        ("src/fines.rs", "Penalties for late returns"),
        ("src/letters.rs", "Email that reminds people of a late book"),
    ] {
        sample.purpose(&format!("file:{path}"), purpose);
    }
    sample.chat("a", "Children never have to pay when they come back late", &["src/fines.rs"], "Done.");
    sample
}

const LIBRARY_CASES: &[Case] = &[
    ("Children under twelve should pay half when they are late", &["src/fines.rs"], &["src/letters.rs"]),
    ("El correo de aviso sale dos veces", &["src/letters.rs"], &[]),
    ("Print the shelf label with bigger letters", &["src/shelves.rs"], &["src/letters.rs"]),
    ("New readers cannot sign up on Sundays", &["src/members.rs"], &[]),
    ("Let a member keep a book at home for a month", &["src/loans.rs"], &["src/shelves.rs", "src/members.rs"]),
    ("Which is better for a trip in May, Lisbon or Porto?", &[], &[]),
    ("Traduce al inglés: me gusta el verano", &[], &[]),
    ("Thanks, that was very helpful", &[], &[]),
];

const WEB: &[(&str, &str)] = &[
    ("README.md", "# Shop\nA web shop.\n"),
    ("src/payments/form.ts", "import { pay } from './client.generated';\n/** Where people type their card. */\nexport function paymentForm(number: string) {\n  return pay(number);\n}\n"),
    ("src/payments/receipt.ts", "/** What people get after they pay. */\nexport function receipt(cents: number) {\n  return String(cents);\n}\n"),
    ("src/payments/client.generated.ts", concat!("// @generated by openapi. Do not edit.\nexport const pay = (number: string) => number;\n", "export const field = 'a long line that no person ever wrote by hand';\nexport const other = 'a long line that no person ever wrote by hand';\n")),
    ("src/payments/types.ts", "// Code generated by the api. DO NOT EDIT.\nexport interface Payment { number: string }\nexport interface Refund { number: string }\n"),
    ("src/payments/locales/en.json", "{\"card\": \"Card number\", \"pay\": \"Pay now\"}\n"),
    ("src/payments/locales/fr.json", "{\"card\": \"Numero de carte\", \"pay\": \"Payer maintenant\"}\n"),
    ("src/payments/locales/de.json", "{\"card\": \"Kartennummer\", \"pay\": \"Jetzt bezahlen\"}\n"),
    ("src/search/box.ts", "/** Where people look for things. */\nexport function box() {\n  return '';\n}\n"),
];

fn web() -> Sample {
    let sample = Sample::new(WEB);
    sample.purpose("folder:src/search", "Looks for products by name");
    sample
}

const WEB_CASES: &[Case] = &[
    ("The payments form loses the last digit of the payments", &["src/payments/form.ts", "src/payments/receipt.ts"], &["src/payments/locales/en.json"]),
    ("Payments are slow, look at the payments", &["src/payments/form.ts", "src/payments/receipt.ts"], &["src/payments/locales/en.json"]),
    ("The German text of the payments is wrong, fix the payments", &["src/payments/locales/de.json"], &["src/payments/form.ts", "src/payments/receipt.ts", "src/payments/locales/en.json"]),
    ("Regenerate the client.generated.ts file", &["src/payments/client.generated.ts"], &["src/payments/form.ts"]),
];

const STOCK: &[&str] = &["garden/stockroom.py"];

const SEEN: &[Case] = &[
    ("Shipping to France should be free above fifty euros", &["garden/postage.py"], &["tests/test_postage.py", "garden/vat.py"]),
    ("Cambia los gastos de envío para Francia", &["garden/postage.py"], &["tests/test_postage.py"]),
    ("El total de la cesta sale mal cuando hay dos iguales", &["garden/cart.py"], &[]),
    ("Our customers never see the tax on the invoice", &["garden/pdfs.py", "garden/vat.py"], &["tests/test_vat.py"]),
    ("Los impuestos de Portugal son el 23", &["garden/vat.py"], &["tests/test_vat.py"]),
    ("The greenhouse count is off again", STOCK, &[]),
    ("Heavy boxes to the islands are charged once", &["garden/postage.py"], &["tests/test_postage.py"]),
    ("What is the capital of Mongolia?", &[], &[]),
    ("Write me a birthday message for my sister", &[], &[]),
    ("Gracias, eso es todo por hoy", &[], &[]),
    ("Add the French translation of the invoice title", &["garden/locales/fr.json"], &["garden/locales/en.json", "garden/pdfs.py", "garden/locales/de.json"]),
    ("Postage is wrong in postage.py", &["garden/postage.py"], &["tests/test_postage.py"]),
];

const CLINIC_CASES: &[Case] = &[
    ("Show allergies in red on the animal's history", &["src/pets/record.ts"], &[]),
    ("Los recordatorios llegan dos veces", &["src/reminders/sms.ts"], &[]),
    ("Let people pay with their card twice a month", &["src/billing/charge.ts"], &[]),
    ("La contraseña no se comprueba al entrar", &["src/session/guard.ts"], &[]),
    ("Rebook when a vet is ill does not work from the phone", &["src/calendar/week.ts"], &["src/calendar/slots.ts", "src/reminders/sms.ts"]),
    ("How tall is the Eiffel tower in metres?", &[], &[]),
    ("Cuéntame un chiste sobre gatos", &[], &[]),
    ("Fix the reminders", &["src/reminders/sms.ts"], &[]),
];

#[test]
fn a_request_in_plain_words_brings_its_files() {
    let seen = measure("seen", &garden(), SEEN);
    assert!(seen.0 == 0 && seen.1 == 0, "{seen:?}");
}

/// Before anyone has explained a file, the memory only repeats what the file says of itself. That may bring less, never
/// something else.
#[test]
fn what_files_say_of_themselves_brings_no_wrong_one() {
    for (name, files, cases) in [("garden", GARDEN, SEEN), ("clinic", CLINIC, CLINIC_CASES), ("library", LIBRARY, LIBRARY_CASES)] {
        let (_, wrong, _) = measure(name, &Sample::new(files), cases);
        assert_eq!(wrong, 0, "{name}");
    }
}

#[test]
fn what_programs_write_and_translations_stay_out_unless_asked_for() {
    let web = measure("web", &web(), WEB_CASES);
    assert!(web.0 == 0 && web.1 == 0, "{web:?}");
}

#[test]
fn it_holds_on_other_projects() {
    let held = measure("clinic", &clinic(), CLINIC_CASES);
    assert!(held.0 == 0 && held.1 == 0, "{held:?}");
    // Never tuned for. "Print the shelf label with bigger letters" has one word of its file, and others of many.
    let held = measure("library", &library(), LIBRARY_CASES);
    assert!(held.0 <= 1 && held.1 == 0, "{held:?}");
}

/// The main work stays open while small things are asked beside it.
fn interrupted(side: impl Fn(&Sample)) -> Sample {
    let sample = garden();
    sample.chat("main", "Send every order with its postage and its invoice", &["garden/postage.py", "garden/pdfs.py"], "Postage and the drawing are done.\n\nStill to do:\n- attach the drawing to the message");
    side(&sample);
    sample.say("new", "prompt", "carry on");
    sample
}

#[test]
fn a_side_question_does_not_take_the_place_of_the_work_left_open() {
    let work: Case = ("carry on", &["garden/postage.py", "garden/pdfs.py"], &["tests/test_postage.py", "garden/mailer.py"]);
    let asked = interrupted(|sample| sample.chat("side", "How do I list the branches?", &[], "Use git branch."));
    let typo = interrupted(|sample| sample.chat("side", "Fix the typo in the login text", &["garden/auth.py"], "Fixed the typo."));
    let read = interrupted(|sample| {
        sample.chat("side", "Fix the typo in the login text", &["garden/auth.py"], "Fixed the typo.");
        sample.chat("other", "What does vat do?", &[], "It gives the tax of a country.");
    });
    let mut all = (0, 0, 0);
    for (name, sample) in [("asked", &asked), ("typo", &typo), ("read", &read)] {
        for prompt in ["carry on", "sigue"] {
            let (missing, wrong, size) = measure(name, sample, &[(prompt, work.1, work.2)]);
            all = (all.0 + missing, all.1 + wrong, all.2 + size);
        }
    }
    assert!(all.0 == 0 && all.1 == 0, "{all:?}");
    // The later chat finished it, so the last work is where things stand.
    let done = interrupted(|sample| sample.chat("later", "Attach the drawing to the message", &["garden/mailer.py"], "The drawing is attached to the message."));
    assert!(done.given("carry on").0.contains("garden/mailer.py"));
}
