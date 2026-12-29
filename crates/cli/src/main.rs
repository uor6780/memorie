mod args;

use anyhow::{Context, Result, bail};
use args::Args;
use digest::indented;
use std::{
    env,
    ffi::OsString,
    io::{self, IsTerminal, Read, Write},
    iter, panic,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    process::ExitCode,
    str::FromStr,
    time::Duration,
};
use store::{NewNote, Store, registry};

const HELP: &str = "\
Memorie: one shared memory per project for every coding agent.

Usage: memorie <command>

  install [agent]              Install Memorie in an agent, or in all it finds, for every project. Claude Code and
                               Claude Desktop are set up together
                               Claude Code also gets earlier compaction of chats and subagents. Every
                               tool, skill and connector stays available to both
      --no-savings             Only the memory, without those savings, also in later updates
      --savings                All of them again, also the ones you deleted
      --window <n>             Claude Code only: compact chats before n tokens (default: by how big yours
                               are when they start)
      --lean-main              Claude Code only: the main session leaves the connectors it never used in
                               your chats to a subagent, so using one takes a subagent; each install looks
                               again
      --repair                 Only put back what is missing, broken or old in the agents that have Memorie. It also
                               happens by itself, once a day and when the app opens
  uninstall <agent>            Remove what install added, for good
  join [--agent <name>]        Set up this project for the agent that runs it
  open [dir]                   Index a project and add it to your list
  agents                       List the agents Memorie knows and whether they are connected
  connect <agent>              Connect an agent to this project, or print how to do it by hand
  disconnect <agent>           Remove the connection
  status                       Show what is connected and what is stored
  map [folder|file|flow]       Explain the project to an agent, or one part of it in depth
      --max <characters>
  carry [request]              Print what a new chat needs to carry on: what you said in earlier chats, word for
                               word, and where the work stands. With a request, also what it needs
  learn [--author <name>]      Save what an agent learned: a JSON batch on standard input
  guide [topic]                Print a guide for agents: start, read-map, build-map, learn, cli or files
  search <words> [--limit n]   Search files, notes, chats and errors
  gather                       Answer many reads and searches of the code in one reply
      --read <file[:10-80]>  --outline <file>  --search <regex>  --glob <pattern>
      --symbol <name>  --memory <words>  --max-tokens <n>   (all but the last can be repeated;
      without options, the same as a JSON request on standard input)
  note <text>                  Save a note
      --kind <decision|finding|failed_attempt|todo>   (default: finding)
      --why <text>  --evidence <text>  --author <name>
      --keyword <word>  --file <path>                 (both can be repeated)
  notes [--all]                List current notes, or all of them
  errors [--all]               List open errors, or all of them
      --close <id>  --reopen <id>   Mark one as solved, or undo that (both can be repeated)
  show <id>                    Print an event's original text, or note:<id> or error:<id>
  usage [--help]               Show what your chats with Claude Code really spend, in tokens
  prefix [--help]              Show what every chat loads before it starts, and what can be turned off
  keeper                       List things to tidy
  keeper --run [--agent claude]   Tidy them, optionally with your own agent
  keeper --undo <run>          Undo a Keeper run
  keeper --off, --on           Whether Memorie also tidies by itself, once a day, only what is certain
  page                         Write MEMORIE.md, the page that tells every agent what this project is
      --no  Not in this project                 --off  In no project by itself      --on  By itself again
  faults [text]                Show the list of Memorie's own faults, or add one. Off until you choose the file
      --to <file>  --off
  share                        Put this project's map in its repository, in the branch memorie-map, for everyone
                               who clones it, and keep it up to date
      --get  Load the map of a repository that shares it      --sync  Bring and send what changed
      --status  Show whether it is shared                     --off  Stop sharing it on this computer
  export                       Print the project's memory as JSON
  mcp                          Serve the memory over MCP, for any client
  hook <claude|codex>          Handle an agent's hook (used by agents)
  update                       Install the newest version now. Memorie also does it by itself, every few hours
      --check  Only say if there is one      --off  Not by itself      --on  By itself again
  version                      Print the version
  help [command]               Show this text, or only the part about one command

Every command accepts --project <dir>. The default is the current folder's project.
";

/// The part of the help about one command, or all of it when there is no such command.
fn help(command: &str) -> String {
    let is_start = |line: &str| line.strip_prefix("  ").is_some_and(|rest| !rest.starts_with(' '));
    let mut is_wanted = false;
    let part: String = HELP
        .split_inclusive('\n')
        .filter(|line| {
            if line.trim().is_empty() {
                is_wanted = false;
            } else if is_start(line) {
                is_wanted = line.split_whitespace().next() == Some(command);
            }
            is_wanted
        })
        .collect();
    if command == "help" || part.is_empty() { HELP.to_owned() } else { format!("Usage: memorie <command> [--project <dir>]\n\n{part}") }
}

/// The map must answer fast, so a big change is indexed over several calls.
const MAP_SYNC: Duration = Duration::from_secs(2);
/// Agents stop commands that take long.
const JOIN_SYNC: Duration = Duration::from_secs(8);

fn main() -> ExitCode {
    let mut words = env::args_os().skip(1);
    let command = words.next().unwrap_or_default();
    if command == "hook" {
        let words: Vec<String> = words.map(|word| word.to_string_lossy().into_owned()).collect();
        hook(&words);
        return ExitCode::SUCCESS;
    }
    let words: Vec<OsString> = words.collect();
    if command == "update" && words.iter().any(|word| word == "--auto") {
        quietly(|| update::auto(&agent::launchers()?));
        quietly(|| {
            agent::repair();
            Ok(())
        });
        return ExitCode::SUCCESS;
    }
    // The window asks for this before it opens, and reads each step.
    if command == "update" && words.iter().any(|word| word == "--open") {
        let tell = |step| {
            let mut out = io::stdout();
            // The window may have stopped listening. The update goes on.
            let _ = writeln!(out, "{}", if step == update::Step::Newer { "newer" } else { "installed" }).and_then(|()| out.flush());
        };
        quietly(|| update::open(&agent::launchers()?, tell));
        return ExitCode::SUCCESS;
    }
    if command == "keeper" && words.iter().any(|word| word == "--auto") {
        quietly(|| keep(words));
        return ExitCode::SUCCESS;
    }
    let words = iter::once(command).chain(words).map(OsString::into_string).collect::<Result<Vec<_>, _>>();
    let answer = match words {
        Ok(mut words) => {
            let command = words.remove(0);
            run(&command, &words)
        }
        Err(word) => Err(anyhow::anyhow!("'{}' is not valid text", word.display())),
    };
    match answer {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if is_broken_pipe(&error) => ExitCode::SUCCESS,
        Err(error) => {
            // Unlike eprintln, it does not panic when nobody reads the errors.
            let _ = writeln!(io::stderr(), "memorie: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// Whether this shell may not write to Memorie's folder, as in the sandbox of an agent.
fn is_shut_out() -> bool {
    let Ok(data) = store::data_dir() else { return false };
    let lock = std::fs::OpenOptions::new().append(true).create(true).open(data.join("registry.lock"));
    lock.is_err_and(|error| matches!(error.kind(), std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem))
}

/// For what runs unseen: it says nothing and never fails.
fn quietly(work: impl FnOnce() -> Result<()>) {
    panic::set_hook(Box::new(|_| {}));
    let _ = panic::catch_unwind(panic::AssertUnwindSafe(work));
}

/// The daily tidying of a project that already has a memory.
fn keep(words: Vec<OsString>) -> Result<()> {
    let start = match words.iter().position(|word| word == "--project") {
        Some(at) => PathBuf::from(words.get(at + 1).context("--project needs a folder")?),
        None => env::current_dir()?,
    };
    let root = project_root(&start);
    anyhow::ensure!(store::has_memory(&root), "there is no Memorie project here");
    keeper::auto(&root)
}

/// Always answers with JSON and never fails, so a problem here cannot block the agent.
fn hook(words: &[String]) {
    panic::set_hook(Box::new(|_| {}));
    let answer = panic::catch_unwind(|| -> Result<String> {
        let name = words.first().context("missing agent")?;
        // Several commands can answer the same event, each with its part of a long text.
        let part = match words.iter().position(|word| word == "--part") {
            Some(at) => words.get(at + 1).and_then(|part| part.parse().ok()).context("--part needs a number")?,
            None => 1,
        };
        let mut input = Vec::new();
        io::stdin().read_to_end(&mut input)?;
        let input = String::from_utf8_lossy(&input);
        if name == "launch" { Ok(agent::launch().to_owned()) } else { agent::handle_part(name.parse()?, &input, part) }
    });
    let answer = answer.unwrap_or_else(|_| Err(anyhow::anyhow!("it stopped in the middle"))).unwrap_or_else(|error| {
        agent::faults::notice("hook", &format!("{error:#}"));
        "{}".to_owned()
    });
    let _ = writeln!(io::stdout(), "{answer}");
}

fn is_broken_pipe(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<io::Error>()
        .is_some_and(|error| error.kind() == io::ErrorKind::BrokenPipe)
}

/// Saved text may hold control codes that change the terminal or its clipboard, so they are shown as
/// '?'. Files and pipes get the text as it is.
struct Screen {
    out: io::StdoutLock<'static>,
    is_terminal: bool,
}

impl Screen {
    fn new() -> Self {
        let out = io::stdout().lock();
        Self { is_terminal: out.is_terminal(), out }
    }
}

impl Write for Screen {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if !self.is_terminal {
            return self.out.write(bytes);
        }
        let clean: Vec<u8> = bytes
            .iter()
            .map(|&b| if b.is_ascii_control() && !matches!(b, b'\n' | b'\t') { b'?' } else { b })
            .collect();
        self.out.write_all(&clean)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

fn run(command: &str, words: &[String]) -> Result<()> {
    let mut out = Screen::new();
    // 'help usage' is 'usage --help', and the same for every command.
    let (command, words) = match (command, words.first()) {
        ("help" | "--help" | "-h", Some(about)) => (about.as_str(), vec!["--help".to_owned()]),
        _ => (command, words.to_vec()),
    };
    // These read their own options.
    let answer = match command {
        "usage" => Some(usage(&args::split(words.clone()))?),
        "prefix" => Some(prefix::command(&words)?),
        _ => None,
    };
    if let Some(answer) = answer {
        writeln!(out, "{}", answer.trim_end())?;
        return Ok(());
    }
    if matches!(command, "" | "help" | "--help" | "-h")
        || words.first().is_some_and(|word| word == "-h")
        || words.iter().take_while(|word| *word != "--").any(|word| word == "--help")
    {
        out.write_all(help(command).as_bytes())?;
        return Ok(());
    }
    let mut args = Args::new(words);
    let project = args.option("--project")?;
    let is_named = project.is_some();
    let start = project.map_or_else(env::current_dir, |dir| Ok(PathBuf::from(dir)))?;
    let root = match command {
        // These make a project of the very folder they are asked for.
        "open" | "join" => store::find_root(&start),
        _ => project_root(&start),
    };
    let read = || existing(&root);

    match command {
        "--version" | "-V" | "version" => {
            args.finish()?;
            writeln!(out, "memorie {}", env!("CARGO_PKG_VERSION"))?;
        }
        "update" => {
            let (check, off, on) = (args.flag("--check"), args.flag("--off"), args.flag("--on"));
            args.finish()?;
            anyhow::ensure!(u8::from(check) + u8::from(off) + u8::from(on) <= 1, "choose one of --check, --off and --on");
            let said = if off || on {
                update::set_on(on)?;
                if on { "New versions install themselves." } else { "New versions no longer install themselves; 'memorie update' does it." }.to_owned()
            } else if check {
                update::check()?
            } else {
                update::now(&agent::launchers()?)?
            };
            writeln!(out, "{said}")?;
        }
        "open" => {
            let start = args.next_word().map_or(start, PathBuf::from);
            args.finish()?;
            open(&mut out, &start, &store::find_root(&start))?;
        }
        "join" => {
            let name = args.option("--agent")?;
            args.finish()?;
            join(&mut out, &start, &root, name.as_deref())?;
        }
        "install" if args.flag("--repair") => {
            args.finish()?;
            let said = agent::repair();
            writeln!(out, "{}", if said.is_empty() { "Nothing to repair.".to_owned() } else { said.join("\n") })?;
        }
        "install" => {
            let on = match (args.flag("--savings"), args.flag("--no-savings")) {
                (true, true) => bail!("choose --savings or --no-savings"),
                (yes, no) => (yes || no).then_some(yes),
            };
            let main = args.flag("--lean-main");
            let window = args.option("--window")?;
            let name = args.next_word();
            args.finish()?;
            let window = window.map(|size| number::<u64>(&size, "--window needs a number of tokens")).transpose()?;
            anyhow::ensure!(
                !main && window.is_none()
                    || name.as_deref().is_some_and(|name| agent::find_client(name) == Some("claude")),
                "--window and --lean-main work only with Claude Code: memorie install claude --window 200000"
            );
            install(&mut out, name.as_deref(), &agent::Savings { on, main, window })?;
        }
        "uninstall" => {
            let name = args.word("an agent; see memorie agents")?;
            args.finish()?;
            let names = agent::uninstall(known(&name)?.0)?.join(" and ");
            writeln!(out, "Memorie is no longer in {names}. Your projects' memories are still there.")?;
        }
        "connect" => {
            let client = client_name(args)?;
            anyhow::ensure!(root.is_dir(), "{} is not a folder", root.display());
            let exe = agent::install_launcher(&program()?)?;
            tell_newer(&mut out)?;
            let is_automatic = agent::clients()
                .iter()
                .any(|known| known.id == client && known.scope == agent::Scope::Project);
            if !is_automatic {
                writeln!(out, "{}", agent::manual(&root, &client, &exe))?;
                return Ok(());
            }
            // The agent's first chat finds the map ready.
            index::sync(&existing_or_new(&start, &root)?, MAP_SYNC)?;
            let files = agent::connect(&root, &client, &exe)?;
            registry::touch(&root)?;
            writeln!(out, "Connected {client} to {}", root.display())?;
            for file in files {
                writeln!(out, "  {}", file.display())?;
            }
            writeln!(out, "{}", agent::after_connect(&root, &client))?;
            if client == "other" {
                writeln!(out, "\n{}", agent::manual(&root, &client, &exe))?;
            }
        }
        "disconnect" => {
            let client = client_name(args)?;
            let was_connected = agent::status(&root, &client);
            // It also takes away what a half made connection left.
            agent::disconnect(&root, &client)?;
            if was_connected {
                writeln!(out, "Disconnected {client} from {}", root.display())?;
            } else {
                writeln!(out, "{client} had no connection of its own in {}", root.display())?;
            }
            if agent::installed(&client) {
                writeln!(out, "It is still installed for every project; 'memorie uninstall {client}' removes that.")?;
            }
        }
        "agents" => {
            args.finish()?;
            for client in agent::clients() {
                writeln!(out, "{}  {}  {}", client.id, client.name, state(&root, &client))?;
            }
            writeln!(out, "Any other agent: memorie connect <name> prints how to connect it.")?;
        }
        "map" => {
            let max = match args.option("--max")? {
                Some(max) => number(&max, "--max needs a number")?,
                None => atlas::MAX_CHARS,
            };
            let target = args.text()?;
            // An agent with only a shell meets a new repository here, so its map is made on the way.
            let store = match read() {
                Err(_) if registry::project_above(&start).is_some() => Store::open(&root)?,
                found => found?,
            };
            index::sync(&store, MAP_SYNC)?;
            let _ = atlas::ingest(&store);
            let _ = atlas::publish(&store);
            let text = if target.is_empty() {
                atlas::overview(&store, max)?
            } else {
                atlas::zoom(&store, &target, max).or_else(|error| {
                    // In a subfolder, a path can be written as it is seen from there.
                    let path = start.canonicalize().ok().and_then(|here| store.rel_path(&here.join(&target)));
                    path.filter(|path| *path != target).and_then(|path| atlas::zoom(&store, &path, max).ok()).ok_or(error)
                })?
            };
            writeln!(out, "{}", mcp::reference(&text))?;
        }
        "carry" => {
            let request = args.text()?;
            let store = read()?;
            let request = Some(request.as_str()).filter(|request| !request.is_empty());
            let mut texts = vec![agent::carry::text(&store, None, None)?];
            if request.is_some() {
                texts.push(agent::carry::text(&store, None, request)?);
            }
            let files = request.map(|request| agent::carry::files(&store, request)).transpose()?.unwrap_or_default();
            let texts: Vec<_> = texts.into_iter().flatten().chain(files).collect();
            if texts.is_empty() {
                writeln!(out, "Nothing to carry on: no earlier chat of this project is in the memory.")?;
            } else {
                writeln!(out, "{}", texts.join("\n\n"))?;
            }
        }
        "learn" => {
            let author = mcp::client_id(&args.option("--author")?.unwrap_or_default());
            args.finish()?;
            anyhow::ensure!(
                !io::stdin().is_terminal(),
                "send the JSON batch on standard input; 'memorie guide learn' shows its format"
            );
            let batch: serde_json::Value = serde_json::from_reader(io::stdin().lock())
                .context("the batch is not valid JSON; 'memorie guide learn' shows its format")?;
            let store = existing_or_new(&start, &root)?;
            index::sync(&store, MAP_SYNC)?;
            let report = atlas::apply(&store, &author, &batch)?;
            let _ = atlas::publish(&store);
            anyhow::ensure!(
                report.problems.is_empty() || report.saved + report.unchanged > 0,
                "{report}"
            );
            writeln!(out, "{report}")?;
        }
        "guide" => {
            let topic = args.next_word().unwrap_or_else(|| atlas::DEFAULT_GUIDE.into());
            args.finish()?;
            writeln!(out, "{}", mcp::guide(&topic)?)?;
        }
        "status" => {
            args.finish()?;
            status(&mut out, &read()?)?;
        }
        "search" => {
            let limit = match args.option("--limit")? {
                Some(limit) => number::<NonZeroUsize>(&limit, "--limit needs a number from 1")?.get(),
                None => 10,
            };
            let query = args.text()?;
            anyhow::ensure!(!query.is_empty(), "say what to search for");
            let store = read()?;
            let hits = search::search(&store, &query, limit)?;
            if hits.is_empty() {
                writeln!(out, "Nothing found. To look inside the files: memorie gather --search <regex>")?;
            }
            for hit in hits {
                let place = match (&hit.path, hit.line) {
                    (Some(path), Some(line)) => format!("{path}:{line}"),
                    (Some(path), None) => path.clone(),
                    (None, _) => hit.reference.clone(),
                };
                writeln!(out, "{}  {place}  {}", hit.kind, hit.title)?;
                for line in hit.snippet.lines() {
                    writeln!(out, "    {line}")?;
                }
            }
        }
        "gather" => {
            let request = gather_request(args)?;
            let reply = gather::gather_with(&root, &request, |query| {
                let hits = search::search(&read()?, query, 8)?;
                let line = |hit: search::Hit| {
                    format!("{} {}  {}\n{}", hit.kind, hit.path.unwrap_or(hit.reference), hit.title, hit.snippet)
                };
                Ok(hits.into_iter().map(line).collect::<Vec<_>>().join("\n"))
            })?;
            writeln!(out, "{}", reply.text.trim_end())?;
        }
        "note" if args.flag("--session") => {
            // It is chained to other commands of the agent, so it never fails.
            writeln!(out, "{}", agent::note::command(&root, &args.words()))?;
        }
        "note" => {
            let (id, missing) = note(&start, &root, args)?;
            writeln!(out, "Saved note {id}")?;
            // A note about a deleted file is fine, so it is only told.
            for file in missing {
                writeln!(out, "  {file} is not in the project now; check the path if that is a surprise")?;
            }
        }
        "notes" => {
            let all = args.flag("--all");
            args.finish()?;
            let notes = read()?.notes((!all).then_some("current"))?;
            if notes.is_empty() {
                writeln!(out, "{}. Save one with: memorie note <text>", if all { "No notes" } else { "No current notes" })?;
            }
            for note in notes {
                writeln!(out, "{}  {}  {}  {}", note.id, note.kind, note.status, indented(&note.text))?;
                if let Some(why) = note.why {
                    writeln!(out, "    why: {}", indented(&why).replace('\n', "\n  "))?;
                }
                for file in note.files {
                    writeln!(out, "    {}", file.path)?;
                }
            }
        }
        "errors" => {
            let all = args.flag("--all");
            let (close, reopen) = (args.options("--close")?, args.options("--reopen")?);
            args.finish()?;
            if !close.is_empty() || !reopen.is_empty() {
                anyhow::ensure!(!all, "use --all alone, to list every error");
                return mark_errors(&mut out, &read()?, &close, &reopen);
            }
            let errors = read()?.errors((!all).then_some("open"))?;
            if errors.is_empty() {
                writeln!(out, "{}", if all { "No errors" } else { "No open errors" })?;
            }
            let has_open = errors.iter().any(|error| error.status == "open");
            for error in errors {
                writeln!(
                    out,
                    "{}  {}  seen {}  {}",
                    error.id, error.status, error.seen, indented(&error.message)
                )?;
                let place = match (error.path, error.line) {
                    (Some(path), Some(line)) => format!("{path}:{line}  "),
                    (Some(path), None) => format!("{path}  "),
                    _ => String::new(),
                };
                writeln!(out, "    {place}{}", indented(&error.command).replace('\n', "\n  "))?;
            }
            if has_open {
                writeln!(out, "An error closes when its command passes. To close one by hand: memorie errors --close <id>")?;
            }
        }
        "show" => {
            let id = args.word("an id")?;
            args.finish()?;
            writeln!(out, "{}", show(&read()?, &id)?)?;
        }
        "keeper" => match on_or_off(&mut args)? {
            Some(on) => {
                args.finish()?;
                keeper::set_auto(on)?;
                writeln!(out, "{}", if on { "Memorie tidies by itself." } else { "Memorie no longer tidies by itself; 'memorie keeper --run' does it." })?;
            }
            None => keeper(&mut out, &read()?, args)?,
        },
        "page" => {
            let (is_no, choice) = (args.flag("--no"), on_or_off(&mut args)?);
            args.finish()?;
            anyhow::ensure!(!is_no || choice.is_none(), "choose one of --no, --off and --on");
            if let Some(on) = choice {
                share::set_pages(on)?;
                writeln!(out, "{}", if on { "New projects start with MEMORIE.md." } else { "New projects no longer start with MEMORIE.md; 'memorie page' writes it in one." })?;
            } else {
                check_project(&start, &root)?;
                if is_no {
                    if let Err(error) = share::decline_page(&root) {
                        anyhow::ensure!(is_shut_out(), error);
                        // Nothing written counts as a no: the page is offered three times at most.
                        writeln!(out, "Understood: do not write MEMORIE.md. The shell of this chat may not write to Memorie's folder, and it need not: without the page Memorie stops offering it by itself.")?;
                        return Ok(());
                    }
                    writeln!(out, "This project stays without MEMORIE.md, and nobody offers it again. Its memory works the same.")?;
                } else {
                    let files = match share::create_page(&root) {
                        Err(_) if is_shut_out() => anyhow::bail!("{}", agent::by_hand()),
                        files => files?,
                    };
                    if files.is_empty() {
                        writeln!(out, "MEMORIE.md is already up to date.")?;
                    }
                    for file in files {
                        writeln!(out, "Wrote {file}")?;
                    }
                }
            }
        }
        "export" => {
            args.finish()?;
            let store = read()?;
            let mut data = store::export(&store)?;
            data["findings"] = serde_json::to_value(keeper::findings(&store)?)?;
            data["connected"] = agent::clients()
                .iter()
                .map(|client| (client.id.to_owned(), agent::status(&store.root, client.id).into()))
                .collect::<serde_json::Map<_, _>>()
                .into();
            serde_json::to_writer(&mut out, &data).map_err(io::Error::from)?;
            writeln!(out)?;
        }
        "share" => {
            let chosen: Vec<_> = [
                ("--get", share::Action::Get),
                ("--sync", share::Action::Sync),
                ("--off", share::Action::Off),
                ("--status", share::Action::Status),
            ]
            .into_iter()
            .filter(|(name, _)| args.flag(name))
            .map(|(_, action)| action)
            .collect();
            args.finish()?;
            anyhow::ensure!(chosen.len() < 2, "choose one of --get, --sync, --off and --status");
            let text = share::run(&root, chosen.first().copied().unwrap_or(share::Action::Share))?;
            if !text.is_empty() {
                writeln!(out, "{text}")?;
            }
            // The chat that loads it started before the hooks could say so.
            if matches!(chosen.first(), Some(share::Action::Get))
                && let Some(reminder) = share::reminder(&root)
            {
                writeln!(out, "{reminder}")?;
            }
        }
        "faults" => {
            let to = args.option("--to")?;
            let is_off = args.flag("--off");
            faults(&mut out, to, is_off, &args.text()?)?;
        }
        "mcp" => {
            args.finish()?;
            drop(out);
            // The hooks start it too, but this is what is left when they are lost.
            update::keep();
            mcp::serve(is_named.then_some(root.as_path()))?;
        }
        _ => bail!("unknown command '{command}'; see memorie help"),
    }
    Ok(())
}

fn on_or_off(args: &mut Args) -> Result<Option<bool>> {
    match (args.flag("--on"), args.flag("--off")) {
        (true, true) => bail!("choose --on or --off"),
        (on, off) => Ok((on || off).then_some(on)),
    }
}

fn number<T: FromStr>(text: &str, needs: &'static str) -> Result<T> {
    text.parse().ok().context(needs)
}

fn gather_request(mut args: Args) -> Result<gather::Request> {
    let mut request = serde_json::Map::new();
    for key in ["read", "outline", "search", "glob", "symbol", "memory"] {
        let asked = args.options(&format!("--{key}"))?;
        if !asked.is_empty() {
            request.insert(key.to_owned(), asked.into());
        }
    }
    let max = args.option("--max-tokens")?;
    args.finish()?;
    if request.is_empty() && !io::stdin().is_terminal() {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text)?;
        if !text.trim().is_empty() {
            request = serde_json::from_str(&text).context("the request is not a JSON object")?;
        }
    }
    if let Some(max) = max {
        request.insert("max_tokens".into(), number::<u64>(&max, "--max-tokens needs a number")?.into());
    }
    serde_json::from_value(request.into()).context("the request is not understood; see memorie help")
}

/// The project a folder is in, so that a subfolder reads and writes the same memory.
fn project_root(start: &Path) -> PathBuf {
    let root = store::find_root(start);
    if store::has_memory(&root) { root } else { registry::project_above(start).unwrap_or(root) }
}

/// The memory of a project. Asking about a folder never makes one.
fn existing(root: &Path) -> Result<Store> {
    if !store::has_memory(root) {
        anyhow::ensure!(root.is_dir(), "{} is not a folder", root.display());
        bail!("there is no Memorie project in {}; 'memorie open' in that folder adds it", root.display());
    }
    let store = Store::open(root)?;
    // Tried again later when another process is writing.
    let _ = digest::repair(&store);
    Ok(store)
}

/// The memory of a project, made now if it has none.
fn existing_or_new(start: &Path, root: &Path) -> Result<Store> {
    if !store::has_memory(root) {
        check_project(start, root)?;
    }
    Store::open(root)
}

/// Refuses the whole disk or account, and says what to do instead.
fn check_project(start: &Path, root: &Path) -> Result<()> {
    anyhow::ensure!(root.is_dir(), "{} is not a folder", root.display());
    if agent::check_root(root).is_ok() {
        return Ok(());
    }
    let start = start.canonicalize().unwrap_or_else(|_| start.to_path_buf());
    let folder = if start.is_file() { start.parent().unwrap_or(&start) } else { &start };
    // Some people keep their settings in a Git repository that is the whole home folder.
    anyhow::ensure!(
        folder == root || agent::check_root(folder).is_err(),
        "{} is not a project of its own: it belongs to the Git repository in {}, which holds far more than one \
         project. Run 'git init' in it and try again",
        folder.display(),
        root.display()
    );
    bail!(
        "{} is not a project: it holds far more than one, so Memorie does not read it, even if it is a Git \
         repository. Go to the folder of one project and run 'memorie open' there",
        root.display()
    )
}

/// The agent asked for, by its id when Memorie knows it: 'Claude Code' is 'claude'.
fn client_name(mut args: Args) -> Result<String> {
    let name = args.word("an agent; see memorie agents")?;
    args.finish()?;
    Ok(agent::find_client(&name).map_or(name, str::to_owned))
}

fn known(name: &str) -> Result<(&'static str, &'static str)> {
    let id = agent::find_client(name);
    agent::clients()
        .into_iter()
        .find(|client| Some(client.id) == id)
        .map(|client| (client.id, client.name))
        .with_context(|| {
            format!(
                "Memorie does not know '{name}'. Open Memorie, choose 'Any other agent' and then Manual to \
                 copy its settings; 'memorie agents' lists the ones it knows"
            )
        })
}

/// This program, in a place where agents can keep finding it.
fn program() -> Result<PathBuf> {
    let exe = env::current_exe()?.canonicalize()?;
    agent::check_place(&exe)?;
    Ok(exe)
}

/// Says when agents run another version than this one: a newer one, or the one before an update that was not opened.
fn tell_newer(out: &mut impl Write) -> Result<()> {
    if let Some(version) = agent::kept_newer() {
        writeln!(
            out,
            "Agents keep using Memorie {version}, which is newer than this one ({}).",
            env!("CARGO_PKG_VERSION")
        )?;
        return Ok(());
    }
    if let Some(app) = agent::newer_app() {
        writeln!(out, "Agents still use the Memorie from before {} changed; open it once to update them.", app.display())?;
    }
    Ok(())
}

/// One agent, or every agent on this computer.
fn install(out: &mut impl Write, name: Option<&str>, savings: &agent::Savings) -> Result<()> {
    let launcher = agent::install_launcher(&program()?).context(
        "Memorie could not write in your home folder. If a sandbox blocks it, allow this command and run it again",
    )?;
    tell_newer(out)?;
    let chosen = match name {
        Some(name) => vec![known(name)?],
        None => {
            // Its tools would cost tokens in every chat, also in those about something else, so it is asked for by name.
            let wanted = |client: &agent::Client| client.detected && client.id != "claude-desktop";
            agent::clients().into_iter().filter(wanted).map(|client| (client.id, client.name)).collect()
        }
    };
    let mut ready = 0;
    for (id, name) in &chosen {
        match agent::set_up(id, &launcher, savings) {
            Ok(done) => {
                ready += done.ready;
                for line in done.lines {
                    writeln!(out, "{line}")?;
                }
            }
            Err(error) if chosen.len() == 1 => return Err(error),
            Err(error) => writeln!(out, "{name} is not ready: {error:#}.")?,
        }
    }
    if name.is_none() {
        if chosen.is_empty() {
            writeln!(out, "No agent that Memorie knows was found on this computer.")?;
        }
        writeln!(
            out,
            "For any other agent, open Memorie, choose 'Any other agent' and then Manual. An agent with a \
             terminal can also run 'memorie guide'."
        )?;
    }
    if ready > 0 {
        // The agent that ran the command reads this.
        writeln!(
            out,
            "Open a new chat in any project; Memorie starts by itself.\n\
             From then on every agent shares one memory of each project: a new chat gets where the work stands and what \
             was said, without reading it all again.\n\
             Nobody has to ask for it, and it repairs and updates itself. A new project starts with MEMORIE.md, a page \
             that says what the project is."
        )?;
    }
    anyhow::ensure!(chosen.is_empty() || ready > 0, "nothing is ready yet; see above");
    Ok(())
}

fn count_files(count: usize) -> String {
    if count == 1 { "1 file".to_owned() } else { format!("{count} files") }
}

/// Everything an agent needs to start, printed for the agent itself.
fn join(out: &mut impl Write, start: &Path, root: &Path, name: Option<&str>) -> Result<()> {
    const BLOCKED: &str = "Memorie could not write its data. If a sandbox blocks writing outside the \
                           project, ask the person for permission and run this again. If you cannot run commands there, the \
                           person can open Memorie, choose Manual and copy the text for you";
    check_project(start, root)?;
    let launcher = agent::install_launcher(&program()?).context(BLOCKED)?;
    let store = Store::open(root).context(BLOCKED)?;
    let synced = index::sync(&store, JOIN_SYNC)?;
    let project = registry::touch(root).context(BLOCKED)?;
    let _ = atlas::ingest(&store);

    let files = count_files(synced.scanned);
    writeln!(out, "Memorie now remembers this project: {} ({files}).", project.name)?;
    tell_newer(out)?;
    if !synced.complete {
        writeln!(out, "It is still reading the files; the next commands continue.")?;
    }
    let client = name.and_then(agent::find_client);
    let is_automatic = |id: &str| {
        agent::clients().iter().any(|known| known.id == id && known.scope == agent::Scope::Project)
    };
    match client.filter(|id| is_automatic(id)) {
        Some(id) => match agent::connect(root, id, &launcher) {
            Ok(files) => {
                writeln!(out, "Connected {id} through:")?;
                for file in files {
                    writeln!(out, "  {}", file.display())?;
                }
                writeln!(
                    out,
                    "Tell the person: MCP starts in a new chat or after a restart. {}",
                    agent::after_connect(root, id)
                )?;
            }
            Err(error) => writeln!(out, "MCP is not connected: {error:#}\nThe commands below work anyway.")?,
        },
        None => writeln!(
            out,
            "MCP is not set up for {}. The commands below work without it. For MCP too, the person can \
             copy the settings from Memorie, under Manual.",
            name.unwrap_or("this agent")
        )?,
    }
    let _ = atlas::publish(&store);

    let run = agent::command(&launcher);
    let author = mcp::client_id(client.or(name).unwrap_or_default());
    writeln!(
        out,
        "\nThe memory works RIGHT NOW, without waiting for MCP. In {}:\n  \
         {run} map [folder|file|flow]\n  \
         {run} search <words>\n  \
         {run} note <text> --author {author}\n  \
         {run} learn --author {author}   (a JSON batch on standard input)\n\n\
         The map now:\n",
        root.display()
    )?;
    writeln!(out, "{}", mcp::reference(&atlas::overview(&store, atlas::MAX_CHARS)?))?;
    writeln!(
        out,
        "\nNext step: if the map above does not explain the project yet, describe it once, now. Read\n  \
         {run} guide build-map\n\
         and send what you learn in batches to 'learn'. Keep it in proportion to the project's size: {}. \
         If it is already explained, just use it.",
        files
    )?;
    Ok(())
}

fn open(out: &mut impl Write, start: &Path, root: &Path) -> Result<()> {
    let store = existing_or_new(start, root)?;
    let report = index::sync(&store, Duration::from_secs(60))?;
    let project = registry::touch(root)?;
    writeln!(
        out,
        "{}: {}, {} updated, {} removed",
        project.name,
        count_files(report.scanned),
        report.updated,
        report.removed
    )?;
    if !report.complete {
        writeln!(out, "Not finished yet; run it again to continue.")?;
    }
    Ok(())
}

/// Closes and reopens errors by hand. Nothing changes when one of the ids is wrong.
fn mark_errors(out: &mut impl Write, store: &Store, close: &[String], reopen: &[String]) -> Result<()> {
    let known = store.errors(None)?;
    let find = |id: &String| -> Result<&store::ErrorRow> {
        let id: i64 = number(id.strip_prefix("error:").unwrap_or(id), "an error's id is a number; see memorie errors --all")?;
        known.iter().find(|error| error.id == id).with_context(|| format!("there is no error {id}; see memorie errors --all"))
    };
    let close = close.iter().map(find).collect::<Result<Vec<_>>>()?;
    let reopen = reopen.iter().map(find).collect::<Result<Vec<_>>>()?;
    for error in close {
        let id = error.id;
        if store.close_error(id)? {
            writeln!(out, "Closed error {id}: {}", indented(&error.message))?;
            writeln!(out, "  It opens again if it comes back, or with: memorie errors --reopen {id}")?;
        } else {
            writeln!(out, "Error {id} was already closed.")?;
        }
    }
    for error in reopen {
        let is_changed = store.reopen_error(error.id)?;
        let done = if is_changed { "is open again" } else { "was already open" };
        writeln!(out, "Error {} {done}: {}", error.id, indented(&error.message))?;
    }
    // Agents that read files see it too.
    let _ = atlas::publish(store);
    Ok(())
}

/// What the meter says, or why there is nothing to measure.
fn usage(words: &[String]) -> Result<String> {
    let text = meter::command(words)?;
    let is_for_people = !words.iter().any(|word| matches!(word.as_str(), "--json" | "--help" | "-h"));
    let base = env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".claude")));
    match base.map(|base| base.join("projects")) {
        Some(records) if is_for_people && !records.is_dir() => Ok(format!(
            "Nothing to measure yet: Claude Code has no records on this computer.\n\
             They appear in {} after the first chat. Other agents are not measured.",
            records.display()
        )),
        _ => Ok(text),
    }
}

fn state(root: &Path, client: &agent::Client) -> &'static str {
    if agent::installed(client.id) {
        "ready in every project"
    } else if agent::status(root, client.id) {
        "connected"
    } else if client.detected {
        "found, not connected"
    } else {
        "not connected"
    }
}

fn status(out: &mut impl Write, store: &Store) -> Result<()> {
    let root = store.root.as_path();
    writeln!(out, "{}", root.display())?;
    tell_newer(out)?;
    for client in agent::clients() {
        writeln!(out, "  {}: {}", client.id, state(root, &client))?;
        if client.id == "claude" {
            // Settings that cannot be read are told below.
            let savings = agent::savings().unwrap_or_default();
            let savings = if savings.is_empty() { "none".to_owned() } else { savings.join("; ") };
            writeln!(out, "    savings: {savings}")?;
        }
    }
    for problem in agent::problems() {
        writeln!(out, "  not repaired: {problem}")?;
    }
    let stats = store.stats()?;
    writeln!(out, "  files: {} (about {} tokens)", stats.files, stats.tokens)?;
    writeln!(out, "  notes: {} current, {} stale", stats.notes, stats.stale_notes)?;
    writeln!(out, "  errors: {} open, {} closed", stats.open_errors, stats.closed_errors)?;
    writeln!(out, "  chats: {}", stats.sessions)?;
    // As last measured, because reading long chats again would keep the person waiting.
    let known = std::env::home_dir().map(|home| meter::known(&home));
    match known.as_ref().and_then(|known| known.totals(Some(root))) {
        Some(totals) => writeln!(out, "  tokens in Claude Code: {} Details: memorie usage --savings --project .", meter::line(&totals))?,
        None if known.is_some_and(|known| known.totals(None).is_some()) => {
            writeln!(out, "  tokens in Claude Code: no chats counted in this project yet")?
        }
        None => writeln!(out, "  tokens in Claude Code: not counted yet. Count them: memorie usage --savings")?,
    }
    Ok(())
}

/// The text behind an id as agents see it: `12`, `event:12`, `note:3` or `error:4`.
fn show(store: &Store, id: &str) -> Result<String> {
    let (kind, number) = id.split_once(':').unwrap_or(("event", id));
    let number: i64 = self::number(number, "an id is a number, such as 12, note:3 or error:4")?;
    let text = match kind {
        "event" => store.event(number)?.map(|event| event.body),
        "note" => store.note(number)?.map(|note| match note.why {
            Some(why) => format!("{}\nWhy: {}", indented(&note.text), indented(&why)),
            None => indented(&note.text),
        }),
        "error" => store.errors(None)?.into_iter().find(|error| error.id == number).map(|error| {
            let place = error.path.map(|path| format!("\nFile: {path}")).unwrap_or_default();
            format!("{}{place}\nCommand: {}\nStatus: {}", indented(&error.message), indented(&error.command), error.status)
        }),
        _ => bail!("unknown kind of id '{kind}'; use event, note or error"),
    };
    text.with_context(|| format!("there is no {kind} {number}"))
}

/// The id of the new note, and the files it names that do not exist.
fn note(start: &Path, root: &Path, mut args: Args) -> Result<(i64, Vec<String>)> {
    let kind = args.option("--kind")?.unwrap_or_else(|| "finding".into());
    let author = match args.option("--author")? {
        Some(name) => mcp::client_id(&name),
        None => "user".into(),
    };
    let why = args.option("--why")?;
    let evidence = args.option("--evidence")?;
    let keywords = args.options("--keyword")?;
    let paths = args.options("--file")?;
    let mut text = args.text()?;
    if text.is_empty() && !io::stdin().is_terminal() {
        io::stdin().read_to_string(&mut text)?;
    }
    let store = existing_or_new(start, root)?;
    let here = env::current_dir()?;
    let files = paths
        .iter()
        .map(|path| {
            store
                .rel_path(&here.join(path))
                .or_else(|| store.rel_path(Path::new(path)))
                .with_context(|| format!("{path} is outside the project"))
        })
        .collect::<Result<Vec<String>>>()?;
    let missing = files.iter().filter(|file| !store.root.join(file).exists()).cloned().collect();
    let id = store.add_note(&NewNote {
        kind,
        text: digest::redact(&text),
        why: why.map(|why| digest::redact(&why)),
        keywords: keywords.iter().map(|word| digest::redact(word)).collect(),
        evidence: evidence.map(|evidence| digest::redact(&evidence)),
        author,
        session: None,
        files,
    })?;
    Ok((id, missing))
}

/// One list for every chat, so a second file is never started while the first is in use.
fn faults(out: &mut impl Write, to: Option<String>, is_off: bool, text: &str) -> Result<()> {
    let asked = [to.is_some(), is_off, !text.is_empty()].into_iter().filter(|is_asked| *is_asked).count();
    anyhow::ensure!(asked < 2, "choose one: --to <file>, --off or the text of a fault");
    let list = agent::faults::file();
    if let Some(path) = to {
        if let Some(list) = list.filter(|list| list.is_file()) {
            let same = |path: &Path| path.canonicalize().ok();
            anyhow::ensure!(
                same(&list) == same(Path::new(&path)),
                "the list is already {}. To keep it somewhere else, move that file first; to stop using it, run \
                 'memorie faults --off'",
                list.display()
            );
        }
        writeln!(out, "Faults of Memorie are kept in {}", agent::faults::turn_on(Path::new(&path))?.display())?;
    } else if is_off {
        agent::faults::turn_off()?;
        writeln!(out, "Faults are no longer kept. The list stays where it is.")?;
    } else if !text.is_empty() {
        let is_new = agent::faults::add(text)?;
        writeln!(out, "{}", if is_new { "Added to the list." } else { "Already in the list." })?;
    } else if let Some(path) = list {
        match std::fs::read_to_string(&path) {
            Ok(text) => writeln!(out, "{}\n\n{}", path.display(), text.trim_end())?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                writeln!(out, "{}\n\nNothing in the list.", path.display())?;
            }
            Err(error) => return Err(error).with_context(|| format!("cannot read {}", path.display())),
        }
    } else {
        writeln!(out, "Off. Turn it on with: memorie faults --to <file>")?;
    }
    Ok(())
}

fn keeper(out: &mut impl Write, store: &Store, mut args: Args) -> Result<()> {
    let run = args.flag("--run");
    let agent = args.option("--agent")?;
    let undo = args.option("--undo")?;
    args.finish()?;
    if let Some(id) = undo {
        anyhow::ensure!(!run, "use --run or --undo, not both");
        keeper::undo(store, number(&id, "--undo needs the number of a run")?)?;
        writeln!(out, "Run {id} undone")?;
    } else if run {
        let report = keeper::run(store, keeper::RunOpts { agent })?;
        writeln!(out, "Run {}: {}", report.run_id, report.message)?;
        let has_changes = !report.changes.is_empty();
        for change in report.changes {
            writeln!(out, "  {change}")?;
        }
        if has_changes {
            writeln!(out, "Undo with: memorie keeper --undo {}", report.run_id)?;
        }
    } else {
        anyhow::ensure!(agent.is_none(), "--agent goes with --run");
        write!(out, "{}", keeper::last_auto(store)?)?;
        let findings = keeper::findings(store)?;
        if findings.is_empty() {
            writeln!(out, "Nothing to tidy")?;
        }
        for finding in findings {
            writeln!(out, "{}  {}", finding.kind, finding.title)?;
            writeln!(out, "    {}", finding.detail)?;
        }
    }
    Ok(())
}
