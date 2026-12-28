//! M0 display path. M1 replaces `open` with the click-through panel.

/// The macos process has no window yet. The line is the whole message.
pub fn open() {
    eprintln!("mac: no display");
}
