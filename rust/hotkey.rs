//! Global Windows hotkey (Ctrl+Alt+L) that locks the vault.

#[cfg(windows)]
mod imp {
    use std::{mem::zeroed, ptr::null_mut};

    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, WM_HOTKEY};

    const HOTKEY_ID: i32 = 0x4b56;

    pub struct GlobalHotkey {
        active: bool,
    }

    impl GlobalHotkey {
        pub fn register() -> Self {
            let modifiers = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
            let active =
                unsafe { RegisterHotKey(null_mut(), HOTKEY_ID, modifiers, 'L' as u32) } != 0;
            Self { active }
        }

        pub fn pressed(&self) -> bool {
            if !self.active {
                return false;
            }
            let mut pressed = false;
            unsafe {
                let mut message: MSG = zeroed();
                while PeekMessageW(&mut message, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 {
                    if message.message == WM_HOTKEY && message.wParam == HOTKEY_ID as usize {
                        pressed = true;
                    }
                }
            }
            pressed
        }
    }

    impl Drop for GlobalHotkey {
        fn drop(&mut self) {
            if self.active {
                unsafe {
                    UnregisterHotKey(null_mut(), HOTKEY_ID);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct GlobalHotkey;

    impl GlobalHotkey {
        pub fn register() -> Self {
            Self
        }
        pub fn pressed(&self) -> bool {
            false
        }
    }
}

pub use imp::GlobalHotkey;
