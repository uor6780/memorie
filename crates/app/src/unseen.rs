//! Makes the window of a check impossible to see: the person may be using the computer.
//! It is never ordered in. The rest only matters if something else ever tried to show it.

use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSBitmapImageFileType, NSBitmapImageRep, NSImage};
use objc2_foundation::{NSDictionary, NSError};
use std::{fs, path::PathBuf};
use tao::{
    event_loop::EventLoop,
    platform::macos::{ActivationPolicy, EventLoopExtMacOS, WindowExtMacOS},
    window::Window,
};
use wry::{WebView, WebViewExtMacOS};

/// No Dock icon and no focus, now and when the event loop starts. Goes before any window.
pub fn prohibit<T>(events: &mut EventLoop<T>) {
    events.set_activation_policy(ActivationPolicy::Prohibited);
    events.set_activate_ignoring_other_apps(false);
    let main = MainThreadMarker::new().expect("the app starts on the main thread");
    NSApplication::sharedApplication(main).setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
}

pub fn hide(window: &Window) {
    let _ = window.set_ignore_cursor_events(true);
    // SAFETY: tao keeps this window alive for as long as `window`, and this is the main thread.
    let window = unsafe { Retained::retain(window.ns_window().cast::<objc2_app_kit::NSWindow>()) };
    let window = window.expect("the window exists");
    window.setAlphaValue(0.0);
    window.setCanHide(true);
    assert!(!window.isVisible(), "the window of a check must never be shown");
}

/// Saves what WebKit drew, and then runs `done` with whether it could.
pub fn snapshot(view: &WebView, path: PathBuf, done: impl Fn(bool) + 'static) {
    let handler = block2::RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
        // SAFETY: WebKit gives a valid image or nothing.
        let saved = unsafe { image.as_ref() }.and_then(png).is_some_and(|png| fs::write(&path, png).is_ok());
        done(saved);
    });
    // SAFETY: called on the main thread, with a handler WebKit keeps until it answers.
    unsafe { view.webview().takeSnapshotWithConfiguration_completionHandler(None, &handler) };
}

fn png(image: &NSImage) -> Option<Vec<u8>> {
    let bitmap = NSBitmapImageRep::imageRepWithData(&*image.TIFFRepresentation()?)?;
    // SAFETY: a PNG needs no properties.
    let data = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    Some(data.to_vec())
}
