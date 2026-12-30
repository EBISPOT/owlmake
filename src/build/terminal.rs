//! What is asked of the person at the terminal of a build.

use std::fs::File;

/// A terminal that shows nothing of what is typed, until this is dropped.
#[cfg(unix)]
pub struct Unechoed {
    terminal: std::os::fd::RawFd,
    before: libc::termios,
}

#[cfg(unix)]
impl Unechoed {
    /// `terminal` from here on; `None` where it is none.
    pub fn of(terminal: &File) -> Option<Unechoed> {
        use std::os::fd::AsRawFd;
        let terminal = terminal.as_raw_fd();
        // SAFETY: `before` is written whole where tcgetattr answers 0, and is read only then.
        unsafe {
            let mut before = std::mem::MaybeUninit::<libc::termios>::uninit();
            if libc::tcgetattr(terminal, before.as_mut_ptr()) != 0 {
                return None;
            }
            let before = before.assume_init();
            let mut hidden = before;
            hidden.c_lflag &= !libc::ECHO;
            (libc::tcsetattr(terminal, libc::TCSAFLUSH, &hidden) == 0).then_some(Unechoed { terminal, before })
        }
    }
}

#[cfg(unix)]
impl Drop for Unechoed {
    fn drop(&mut self) {
        // SAFETY: `before` is what the terminal was set to.
        unsafe { libc::tcsetattr(self.terminal, libc::TCSAFLUSH, &self.before) };
    }
}

/// No system but Unix has a terminal of that name.
#[cfg(not(unix))]
pub struct Unechoed;

#[cfg(not(unix))]
impl Unechoed {
    pub fn of(_: &File) -> Option<Unechoed> {
        None
    }
}
