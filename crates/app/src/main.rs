#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod check;
mod clipboard;
#[cfg(target_os = "macos")]
mod dock;
mod look;
#[cfg(target_os = "macos")]
mod menu;
#[cfg(target_os = "macos")]
mod unseen;
mod updates;
mod worker;

use anyhow::{Context, Result, bail};
use app::command::{Command, parse};
use check::Check;
use std::{
    borrow::Cow,
    env, fs,
    panic::{self, AssertUnwindSafe, catch_unwind},
    thread,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Theme, WindowBuilder},
};
use worker::Job;
use wry::{BackgroundThrottlingPolicy, NewWindowResponse, RequestAsyncResponder, WebViewBuilder, http::Response};

const VISIBILITY: &str = "(() => { const post = m => window.ipc.postMessage(JSON.stringify(m)); \
    const tell = () => post({cmd: 'visible', on: !document.hidden}); \
    document.addEventListener('visibilitychange', tell); tell(); })();";
/// A page that keeps ending is opened again right away only this many times, and then after a rest.
const QUICK_REOPENS: usize = 3;
const REOPEN_REST: Duration = Duration::from_secs(5);
const REOPEN_WINDOW: Duration = Duration::from_secs(60);

enum UserEvent {
    Command(Command),
    Script(String),
    /// The system ended the process that draws the page.
    PageGone,
    Reopen,
    /// What the page asked for, answered on the window's thread, where WebKit keeps its requests.
    Answer(RequestAsyncResponder, Response<Cow<'static, [u8]>>),
    Probe,
    Timeout,
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let check = match args.as_slice() {
        [] => {
            if updates::first(true) {
                return Ok(());
            }
            None
        }
        // It has just come from a disk image or Downloads, and must not try again and again.
        [flag] if flag == updates::SETTLED => {
            if updates::first(false) {
                return Ok(());
            }
            None
        }
        // An update has just opened it again, so it does not ask once more.
        [flag] if flag == updates::UPDATED => None,
        [flag] if flag == "--check" => Some(Check::empty(None, false)?),
        [flag, option, seconds] if flag == "--check" && (option == "--wait-join" || option == "--wait-described") => {
            let seconds = seconds.to_str().and_then(|s| s.parse().ok()).context("not a number of seconds")?;
            Some(Check::empty(Some(Duration::from_secs(seconds)), option == "--wait-described")?)
        }
        [flag, option, folders @ ..] if flag == "--check" && option == "--tour" && !folders.is_empty() => {
            Some(Check::tour(folders)?)
        }
        [flag, folder] if flag == "--check" => Some(Check::start(folder.as_ref())?),
        // Older versions of macOS pass the process number to apps opened from the Finder.
        [psn] if psn.to_string_lossy().starts_with("-psn_") => {
            if updates::first(true) {
                return Ok(());
            }
            None
        }
        _ => bail!("usage: memorie-app [--check [<folder> | --tour <folder>... | --wait-join <seconds> | --wait-described <seconds>]]"),
    };
    run(check)
}

fn run(mut check: Option<Check>) -> Result<()> {
    keep_faults();
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut events = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let shown = check.is_none();
    #[cfg(target_os = "macos")]
    if !shown {
        unseen::prohibit(&mut events);
    }
    let proxy = events.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Memorie")
        .with_inner_size(LogicalSize::new(1240.0, 800.0))
        .with_min_inner_size(LogicalSize::new(860.0, 560.0))
        // The page, the title bar and the window follow the theme of the app, so nothing opens in the other one.
        .with_theme(look::chosen())
        // A check is never seen and never takes the keyboard.
        .with_visible(shown)
        .with_focused(shown)
        .with_focusable(shown)
        .with_always_on_bottom(!shown)
        .build(&events)?;
    #[cfg(target_os = "macos")]
    let _menu = if shown {
        menu::remember_place(&window);
        Some(menu::install()?)
    } else {
        unseen::hide(&window);
        None
    };

    let send = {
        let proxy = proxy.clone();
        move |event| {
            let _ = proxy.send_event(event);
        }
    };
    let ipc = send;
    let answers = proxy.clone();
    let mut script = VISIBILITY.to_owned();
    if let Some(check) = &check {
        script.insert_str(0, check::UNSEEN);
        script.push_str(if check.tours() { check::TOUR } else { check::WATCH });
    }
    let builder = WebViewBuilder::new()
        .with_background_color(background(window.theme()))
        .with_devtools(cfg!(debug_assertions))
        .with_initialization_script(script)
        .with_asynchronous_custom_protocol(assets::SCHEME.into(), move |_, request, responder| {
            let answers = answers.clone();
            thread::spawn(move || {
                let answer = catch_unwind(AssertUnwindSafe(|| {
                    // The pictures and the report of a check never carry a person's name.
                    let user = if shown { app::first_name() } else { "" };
                    assets::respond(request.uri().path(), user)
                }));
                // Without an answer the page would wait for ever.
                let answer = answer.unwrap_or_else(|_| assets::failed());
                let _ = answers.send_event(UserEvent::Answer(responder, answer));
            });
        })
        .with_url(format!("{}index.html", assets::ORIGIN))
        .with_navigation_handler(|url| assets::is_own_page(&url))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_ipc_handler(move |request| {
            if assets::is_own_page(&request.uri().to_string())
                && let Some(command) = parse(request.body())
            {
                ipc(UserEvent::Command(command));
            }
        });
    #[cfg(target_os = "macos")]
    let builder = {
        use wry::WebViewBuilderExtDarwin;
        let proxy = proxy.clone();
        builder.with_on_web_content_process_terminate_handler(move || {
            let _ = proxy.send_event(UserEvent::PageGone);
        })
    };
    // wry activates the whole app for a view with focus, and WebKit slows down a page nobody sees.
    let builder = if shown {
        builder
    } else {
        builder.with_focused(false).with_background_throttling(BackgroundThrottlingPolicy::Disabled)
    };
    #[cfg(not(target_os = "linux"))]
    let view = builder.build(&window)?;
    #[cfg(target_os = "linux")]
    let view = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().expect("the window has a layout"))?
    };

    let page = proxy.clone();
    let jobs = worker::start(move |script| {
        let _ = page.send_event(UserEvent::Script(script));
    });
    if let Some(limit) = check.as_ref().map(Check::limit) {
        check::later(proxy.clone(), limit, UserEvent::Timeout);
        check::clock(proxy.clone());
    }

    if shown {
        updates::start();
    }

    let mut gone: Vec<Instant> = Vec::new();
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let evaluate = |script: &str| {
            if let Err(error) = view.evaluate_script(script) {
                eprintln!("cannot reach the page: {error}");
            }
        };
        let job = |job| {
            let _ = jobs.send(job);
        };
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                *flow = check.as_mut().map_or(ControlFlow::Exit, |check| ControlFlow::ExitWithCode(check.closed()));
            }
            Event::WindowEvent { event: WindowEvent::ThemeChanged(theme), .. } => {
                let _ = view.set_background_color(background(theme));
            }
            Event::UserEvent(event) => match event {
                UserEvent::Script(script) => evaluate(&script),
                // Without this the window stays blank. The address says which project was open.
                UserEvent::PageGone => {
                    if let Some(check) = &mut check {
                        check.error("the process that draws the page ended".into());
                    }
                    gone.retain(|at| at.elapsed() < REOPEN_WINDOW);
                    gone.push(Instant::now());
                    let rest = if gone.len() > QUICK_REOPENS { REOPEN_REST } else { Duration::ZERO };
                    check::later(proxy.clone(), rest, UserEvent::Reopen);
                }
                UserEvent::Answer(responder, answer) => responder.respond(answer),
                UserEvent::Reopen => {
                    if let Err(error) = view.reload() {
                        eprintln!("cannot open the page again: {error}");
                    }
                }
                UserEvent::Probe => {
                    if let Some(check) = &check {
                        evaluate(&check.probe());
                    }
                }
                UserEvent::Timeout => {
                    if let Some(check) = &check {
                        *flow = ControlFlow::ExitWithCode(check.finish(None));
                    }
                }
                UserEvent::Command(command) => match command {
                    Command::Ready => {
                        job(Job::Ready);
                        if let Some(check) = &mut check {
                            check.ready();
                            evaluate(&check.show());
                            if !check.tours() {
                                check::later(proxy.clone(), check::SETTLE, UserEvent::Probe);
                            }
                        }
                    }
                    Command::Copy { agent, manual } => job(Job::Copy(agent, manual)),
                    Command::Connect { agents } => job(Job::Connect(agents)),
                    Command::Theme { dark } => {
                        let theme = if dark { Theme::Dark } else { Theme::Light };
                        window.set_theme(Some(theme));
                        let _ = view.set_background_color(background(theme));
                        if let Err(error) = look::choose(theme) {
                            evaluate(&worker::message(&format!("{error:#}")));
                        }
                    }
                    Command::Restart if check.is_none() => match updates::reopen() {
                        Ok(()) => *flow = ControlFlow::Exit,
                        Err(error) => {
                            eprintln!("cannot restart: {error:#}");
                            evaluate(&worker::message("Memorie could not restart. Quit it and open it again"));
                        }
                    },
                    Command::Restart => {}
                    Command::Visible(on) => job(Job::Visible(on)),
                    Command::Connecting(on) => job(Job::Connecting(on)),
                    Command::Forget { project } => job(Job::Forget(project)),
                    Command::NoticeSeen { project, notice } => job(Job::NoticeSeen(project, notice)),
                    Command::NoteStatus { project, note, status } => {
                        job(Job::NoteStatus(project, note, status));
                    }
                    Command::PageError(text) => {
                        if let Some(check) = &mut check {
                            check.error(text);
                        }
                    }
                    Command::Checked(result) => {
                        if let Some(check) = &mut check {
                            if let (Some(width), Some(height)) = (result["resize"][0].as_f64(), result["resize"][1].as_f64()) {
                                window.set_inner_size(LogicalSize::new(width, height));
                            }
                            #[cfg(target_os = "macos")]
                            if let Some(name) = result["snapshot"].as_str()
                                && let Some(path) = check.picture(name)
                            {
                                let proxy = proxy.clone();
                                unseen::snapshot(&view, path, move |saved| {
                                    let script = format!("window.memorieSnapped?.({saved});");
                                    let _ = proxy.send_event(UserEvent::Script(script));
                                });
                            }
                            if check.stepped(&result) {
                                return;
                            }
                            if check.still_waiting(&result) {
                                check::later(proxy.clone(), check::AGAIN, UserEvent::Probe);
                            } else {
                                *flow = ControlFlow::ExitWithCode(check.finish(Some(result)));
                            }
                        }
                    }
                },
            },
            // The Dock shows the icon of the bundle until the app has started.
            #[cfg(target_os = "macos")]
            Event::NewEvents(StartCause::Init) if shown => dock::follow(),
            _ => {}
        }
    })
}

/// An app opened from the Finder has nowhere to print, so its last fault is kept in the memory folder, only on
/// this computer.
fn keep_faults() {
    let print = panic::take_hook();
    panic::set_hook(Box::new(move |fault| {
        print(fault);
        if let Ok(dir) = store::data_dir()
            && store::private_dir(&dir).is_ok()
        {
            let place = fault.location().map(ToString::to_string).unwrap_or_default();
            let thread = thread::current().name().unwrap_or("unnamed").to_owned();
            let said = fault.payload_as_str().unwrap_or("no message");
            let text = format!("Memorie {}, thread {thread}, {place}: {said}\n", env!("CARGO_PKG_VERSION"));
            let _ = fs::write(dir.join("app-fault.txt"), text);
        }
    }));
}

/// The colour of the page, so that opening and resizing the window do not flash.
fn background(theme: Theme) -> (u8, u8, u8, u8) {
    match theme {
        Theme::Dark => (24, 24, 24, 255),
        _ => (255, 255, 255, 255),
    }
}
