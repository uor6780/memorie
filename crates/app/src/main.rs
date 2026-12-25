#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod check;
mod clipboard;
#[cfg(target_os = "macos")]
mod menu;
#[cfg(target_os = "macos")]
mod unseen;
mod worker;

use anyhow::{Context, Result, bail};
use app::command::{Command, parse};
use check::Check;
use std::{
    env,
    thread,
    time::Duration,
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Theme, WindowBuilder},
};
use worker::Job;
use wry::{BackgroundThrottlingPolicy, NewWindowResponse, WebViewBuilder};

const VISIBILITY: &str = "(() => { const post = m => window.ipc.postMessage(JSON.stringify(m)); \
    document.addEventListener('visibilitychange', () => post({cmd: 'visible', on: !document.hidden})); })();";

enum UserEvent {
    Command(Command),
    Script(String),
    /// The system ended the process that draws the page.
    PageGone,
    Probe,
    Timeout,
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let check = match args.as_slice() {
        [] => None,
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
        [psn] if psn.to_string_lossy().starts_with("-psn_") => None,
        _ => bail!("usage: memorie-app [--check [<folder> | --tour <folder>... | --wait-join <seconds> | --wait-described <seconds>]]"),
    };
    run(check)
}

fn run(mut check: Option<Check>) -> Result<()> {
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
        // A check is never seen and never takes the keyboard.
        .with_visible(shown)
        .with_focused(shown)
        .with_focusable(shown)
        .with_always_on_bottom(!shown)
        .build(&events)?;
    #[cfg(target_os = "macos")]
    let _menu = if shown {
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
            thread::spawn(move || {
                // The pictures and the report of a check never carry a person's name.
                let user = if shown { app::first_name() } else { "" };
                responder.respond(assets::respond(request.uri().path(), user));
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
                    Command::Visible(on) => job(Job::Visible(on)),
                    Command::Connecting(on) => job(Job::Connecting(on)),
                    Command::Connect { project, agent } => job(Job::Connect(project, agent, true)),
                    Command::Disconnect { project, agent } => {
                        job(Job::Connect(project, agent, false));
                    }
                    Command::CopyConnect { project, agent } => job(Job::CopyConnect(project, agent)),
                    Command::CopyBuild { project } => job(Job::CopyBuild(project)),
                    Command::Forget { project } => job(Job::Forget(project)),
                    Command::NoticeSeen { project, notice } => job(Job::NoticeSeen(project, notice)),
                    Command::Tidy { project } => job(Job::Tidy(project)),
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
            _ => {}
        }
    })
}

/// The colour of the page, so that opening and resizing the window do not flash.
fn background(theme: Theme) -> (u8, u8, u8, u8) {
    match theme {
        Theme::Dark => (24, 24, 24, 255),
        _ => (255, 255, 255, 255),
    }
}
