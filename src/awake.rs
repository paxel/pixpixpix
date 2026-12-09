//! Keeps the screen awake: no screensaver and no energy saver while a film
//! plays or the slideshow runs.
//!
//! Linux asks the desktop over the session bus and holds the connection, as
//! the desktop lets the screen sleep again when the connection goes. macOS
//! runs `caffeinate` for as long. Where neither answers, nothing happens.

use std::sync::mpsc::{Sender, channel};

/// Asks for the screen to stay awake, and lets it sleep again; the asking
/// runs on a thread of its own, as the desktop may take its time to answer.
pub struct Awake {
    asks: Sender<bool>,
}

impl Default for Awake {
    fn default() -> Self {
        Self::with(system::hold)
    }
}

impl Awake {
    /// `hold` keeps the screen awake for as long as what it returns lives;
    /// `None` when it cannot.
    pub fn with<H: Send + 'static>(mut hold: impl FnMut() -> Option<H> + Send + 'static) -> Self {
        let (asks, asked) = channel();
        std::thread::spawn(move || {
            let mut held = None;
            for on in asked {
                held = match (on, held.take()) {
                    (true, None) => hold(),
                    (true, kept) => kept,
                    (false, _) => None,
                };
            }
        });
        Self { asks }
    }

    /// Keeps the screen awake from now on, or lets it sleep again.
    pub fn set(&self, on: bool) {
        // The thread lives as long as this does; a send cannot fail.
        let _ = self.asks.send(on);
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use zbus::blocking::Connection;

    /// The connection the desktop ties the inhibit to.
    pub struct Hold {
        _bus: Connection,
    }

    pub fn hold() -> Option<Hold> {
        let bus = Connection::session().ok()?;
        bus.call_method(
            Some("org.freedesktop.ScreenSaver"),
            "/org/freedesktop/ScreenSaver",
            Some("org.freedesktop.ScreenSaver"),
            "Inhibit",
            &("pixpixpix", "Showing a film or a slideshow"),
        )
        .ok()?;
        Some(Hold { _bus: bus })
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::process::{Child, Command, Stdio};

    /// The `caffeinate` that runs.
    pub struct Hold {
        child: Child,
    }

    impl Drop for Hold {
        fn drop(&mut self) {
            // It may have ended by itself already.
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    pub fn hold() -> Option<Hold> {
        // -w: it ends with pixpixpix, however pixpixpix ends.
        let child = Command::new("caffeinate")
            .args(["-d", "-i", "-w", &std::process::id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        Some(Hold { child })
    }
}

#[cfg(not(unix))]
mod system {
    pub fn hold() -> Option<()> {
        None
    }
}
