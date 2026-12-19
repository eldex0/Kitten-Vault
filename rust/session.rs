use std::time::{Duration, Instant};

use zeroize::Zeroizing;

pub(crate) struct Clipboard {
    device: arboard::Clipboard,
    text: Zeroizing<String>,
    expires: Instant,
}

impl Clipboard {
    pub(crate) fn set(text: &str, duration: Duration) -> Result<Self, arboard::Error> {
        let mut device = arboard::Clipboard::new()?;
        let text = Zeroizing::new(text.to_owned());
        #[cfg(windows)]
        {
            use arboard::SetExtWindows;
            device.set().exclude_from_monitoring().text(text.as_str())?;
        }
        #[cfg(not(windows))]
        device.set_text(text.as_str())?;
        Ok(Self {
            device,
            text,
            expires: Instant::now() + duration,
        })
    }

    pub(crate) fn expired(&self) -> bool {
        Instant::now() >= self.expires
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        if let Ok(current) = self.device.get_text() {
            let current = Zeroizing::new(current);
            if *current == *self.text {
                let _ = self.device.clear();
            }
        }
    }
}

/// Any session state other than active and unlocked counts as locked.
/// Exposed as a pure function so the rule can be tested off Windows.
pub(crate) fn is_locked_state(session_state: i32, session_flags: i32) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::RemoteDesktop::{WTS_SESSIONSTATE_UNLOCK, WTSActive};
        session_state != WTSActive || session_flags != WTS_SESSIONSTATE_UNLOCK as i32
    }
    #[cfg(not(windows))]
    {
        // Same numeric values as WTSActive (0) and WTS_SESSIONSTATE_UNLOCK (1).
        session_state != 0 || session_flags != 1
    }
}

/// A frame gap of 15 seconds or more means the PC slept or hibernated.
pub(crate) fn pause_requires_lock(gap_secs: Option<f64>) -> bool {
    gap_secs.is_none_or(|seconds| seconds >= 15.0)
}

#[cfg(windows)]
pub(crate) fn locked() -> bool {
    use std::{mem::size_of, ptr::null_mut};
    use windows_sys::Win32::System::RemoteDesktop::{
        WTS_CURRENT_SESSION, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW,
        WTSSessionInfoEx,
    };

    let mut buffer = null_mut();
    let mut length = 0;
    // WTS allocates a suitably aligned buffer on success. Its size and level
    // are checked before reading the active union member.
    unsafe {
        // Fail closed: if Windows cannot report the session state, treat it as locked.
        if WTSQuerySessionInformationW(
            null_mut(),
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buffer,
            &mut length,
        ) == 0
            || buffer.is_null()
        {
            return true;
        }
        let locked = if length as usize >= size_of::<WTSINFOEXW>() {
            let info = &*buffer.cast::<WTSINFOEXW>();
            if info.Level == 1 {
                let data = info.Data.WTSInfoExLevel1;
                is_locked_state(data.SessionState, data.SessionFlags)
            } else {
                true
            }
        } else {
            true
        };
        WTSFreeMemory(buffer.cast());
        locked
    }
}

#[cfg(not(windows))]
pub(crate) fn locked() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_lock_and_sleep_pause_rules() {
        assert!(!is_locked_state(0, 1));
        assert!(is_locked_state(0, 0));
        assert!(is_locked_state(1, 1));
        assert!(is_locked_state(4, 0));
        assert!(is_locked_state(0, 2));
        assert!(!pause_requires_lock(Some(0.5)));
        assert!(!pause_requires_lock(Some(14.9)));
        assert!(pause_requires_lock(Some(15.0)));
        assert!(pause_requires_lock(Some(3600.0)));
        assert!(pause_requires_lock(None));
    }
}
