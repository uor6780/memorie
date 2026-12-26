//! The Dock icon follows the theme of the computer, not the one picked inside the app.

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSImage};
use objc2_foundation::{NSDistributedNotificationCenter, NSOperationQueue, NSString, NSUserDefaults};

/// The dark icon that `scripts/bundle-macos.sh` puts beside the app's own, which is the light one.
const DARK: &str = "Memorie-dark";

/// Shows the right icon now and each time the computer changes its theme.
pub fn follow() {
    update();
    let changed = RcBlock::new(|_| update());
    // SAFETY: the block captures nothing and runs on the main queue. The observer lasts as long as the app.
    let observer = unsafe {
        NSDistributedNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(&NSString::from_str("AppleInterfaceThemeChangedNotification")),
            None,
            Some(&NSOperationQueue::mainQueue()),
            &changed,
        )
    };
    std::mem::forget(observer);
}

fn update() {
    let Some(main) = MainThreadMarker::new() else { return };
    // The app's own appearance is the one the person picked with the button, so the setting itself is read.
    let style = NSUserDefaults::standardUserDefaults().stringForKey(&NSString::from_str("AppleInterfaceStyle"));
    let icon = icon(style.map(|s| s.to_string()).as_deref()).and_then(|name| NSImage::imageNamed(&NSString::from_str(name)));
    // SAFETY: this is the main thread, and AppKit goes back to the icon of the bundle when there is no image.
    unsafe { NSApplication::sharedApplication(main).setApplicationIconImage(icon.as_deref()) };
}

/// The icon to show in place of the bundle's. macOS leaves the setting out when the computer is light.
fn icon(style: Option<&str>) -> Option<&'static str> {
    (style == Some("Dark")).then_some(DARK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_dark_computer_changes_the_icon() {
        assert_eq!(icon(Some("Dark")), Some(DARK));
        assert_eq!(icon(None), None);
        assert_eq!(icon(Some("Light")), None);
    }
}
