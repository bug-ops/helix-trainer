//! Terminal setup and cleanup utilities
//!
//! Provides safe terminal initialization and restoration for TUI applications.

use anyhow::Result;
use crossterm::{
    cursor::{Hide, Show},
    event::{
        DisableBracketedPaste, EnableBracketedPaste, KeyboardEnhancementFlags,
        PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};
use std::{
    io,
    ops::{Deref, DerefMut},
    panic,
};

/// Owns the initialized terminal and restores it when dropped.
///
/// Guarantees restoration on early `?` returns between setup and the normal
/// exit path. Call [`TerminalGuard::restore`] on the normal path to surface
/// restore errors; the `Drop` fallback only logs them.
#[derive(Debug)]
pub struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<io::Stdout>>,
    restored: bool,
}

impl TerminalGuard {
    /// Restore the terminal now and disarm the `Drop` fallback.
    pub fn restore(mut self) -> Result<()> {
        self.restored = true;
        restore_terminal_state()
    }
}

impl Deref for TerminalGuard {
    type Target = Terminal<CrosstermBackend<io::Stdout>>;

    fn deref(&self) -> &Self::Target {
        &self.terminal
    }
}

impl DerefMut for TerminalGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.terminal
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        if !self.restored
            && let Err(e) = restore_terminal_state()
        {
            tracing::error!("Failed to restore terminal on drop: {}", e);
        }
    }
}

/// Initialize terminal for TUI rendering
///
/// Enables raw mode, enters alternate screen, hides cursor, and
/// enables the keyboard enhancement protocol for proper Alt key handling and
/// bracketed paste, so that pasted text is not read as key presses.
///
/// # Returns
///
/// A [`TerminalGuard`] that restores the terminal when dropped.
///
/// # Errors
///
/// Returns the error of the step that failed, after restoring the terminal.
pub fn setup_terminal() -> Result<TerminalGuard> {
    enable_raw_mode()?;
    // No guard exists yet, so a failed step has to be undone here
    let terminal = restore_on_error(enter_tui(), restore_terminal_state)?;

    tracing::debug!("Terminal initialized");

    Ok(TerminalGuard {
        terminal,
        restored: false,
    })
}

/// The steps of [`setup_terminal`] that follow raw mode.
fn enter_tui() -> Result<Terminal<CrosstermBackend<io::Stdout>>> {
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, Hide)?;
    enable_optional_modes(&mut stdout);
    Ok(Terminal::new(CrosstermBackend::new(stdout))?)
}

/// Run `restore` if `setup` failed; the setup error is the one returned.
fn restore_on_error<T>(setup: Result<T>, restore: impl FnOnce() -> Result<()>) -> Result<T> {
    setup.inspect_err(|_| {
        if let Err(e) = restore() {
            tracing::error!("Failed to restore terminal after a failed setup: {}", e);
        }
    })
}

/// Enable the input modes a terminal may not support; the app works without them.
///
/// Each is its own command: the legacy Windows console rejects both, and one
/// rejection must not skip the other.
fn enable_optional_modes(out: &mut impl io::Write) {
    // Like Helix: makes terminals send the Alt modifier instead of composed Unicode chars
    match execute!(
        out,
        PushKeyboardEnhancementFlags(
            KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
        )
    ) {
        Ok(()) => tracing::debug!("Keyboard enhancement protocol enabled"),
        Err(e) => tracing::debug!("Keyboard enhancement not available: {}", e),
    }
    if let Err(e) = execute!(out, EnableBracketedPaste) {
        tracing::debug!("Bracketed paste not available: {}", e);
    }
}

/// Undo [`enable_optional_modes`]; a mode that was never enabled is not an error.
fn disable_optional_modes(out: &mut impl io::Write) {
    if let Err(e) = execute!(out, DisableBracketedPaste) {
        tracing::debug!("Bracketed paste not disabled: {}", e);
    }
    if let Err(e) = execute!(out, PopKeyboardEnhancementFlags) {
        tracing::debug!("Keyboard enhancement not disabled: {}", e);
    }
}

/// Undo everything [`setup_terminal`] did, on a fresh stdout handle.
///
/// The single restore implementation shared by the normal exit path, the
/// [`TerminalGuard`] drop and the panic hook. Idempotent: running it on an
/// already-restored terminal is harmless.
fn restore_terminal_state() -> Result<()> {
    let mut stdout = io::stdout();
    disable_optional_modes(&mut stdout);

    disable_raw_mode()?;
    execute!(stdout, LeaveAlternateScreen, Show)?;

    Ok(())
}

/// Install a panic hook that restores the terminal before the previous hook
/// runs.
///
/// Needed because release builds use `panic = "abort"`: no destructor runs,
/// so without the hook a panic leaves the shell in raw mode on the alternate
/// screen. Call right after [`setup_terminal`].
pub fn install_panic_hook() {
    chain_panic_hook(|| {
        let _ = restore_terminal_state();
    });
}

fn chain_panic_hook(restore: impl Fn() + Send + Sync + 'static) {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        restore();
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use std::{
        sync::Mutex,
        thread::{self, ThreadId},
    };

    use super::*;

    static EVENTS: Mutex<Vec<(ThreadId, &'static str)>> = Mutex::new(Vec::new());

    fn record(event: &'static str) {
        EVENTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((thread::current().id(), event));
    }

    // Elsewhere crossterm may call the console API instead of writing the sequences
    #[cfg(unix)]
    #[test]
    fn bracketed_paste_is_enabled_and_disabled_with_the_other_optional_modes() {
        let mut enabled = Vec::new();
        enable_optional_modes(&mut enabled);
        let mut disabled = Vec::new();
        disable_optional_modes(&mut disabled);

        assert!(String::from_utf8_lossy(&enabled).contains("\x1b[?2004h"));
        assert!(String::from_utf8_lossy(&disabled).contains("\x1b[?2004l"));
    }

    #[test]
    fn only_a_failed_setup_restores_and_its_error_is_kept() {
        let mut restored = 0;
        let mut restore = || {
            restored += 1;
            Err(anyhow::anyhow!("restore failed"))
        };

        let done = restore_on_error(Ok(1), &mut restore);
        let failed = restore_on_error::<()>(Err(anyhow::anyhow!("no size")), &mut restore);

        assert_eq!(done.ok(), Some(1));
        assert_eq!(
            failed.map_err(|e| e.to_string()),
            Err("no size".to_string())
        );
        assert_eq!(restored, 1);
    }

    // Events are keyed by thread and the hooks never panic, so concurrent
    // tests panicking under  cannot break this one.
    #[test]
    fn panic_hook_restores_then_chains_to_previous_hook() {
        panic::set_hook(Box::new(|_| record("previous")));
        chain_panic_hook(|| record("restore"));

        let result = panic::catch_unwind(|| panic!("boom"));
        let _ = panic::take_hook();

        let mine: Vec<_> = EVENTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|(id, _)| *id == thread::current().id())
            .map(|(_, event)| *event)
            .collect();
        assert!(result.is_err());
        assert_eq!(mine, ["restore", "previous"]);
    }
}
