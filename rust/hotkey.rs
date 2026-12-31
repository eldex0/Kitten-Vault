//! Global Windows hotkeys: Ctrl+Alt+L locks the vault and Ctrl+Alt+Q opens
//! the quick-search palette.

#[cfg(windows)]
mod imp {
    use std::{mem::zeroed, ptr::null_mut};

    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, WM_HOTKEY};

    const LOCK_ID: i32 = 0x4b56;
    const QUICK_ID: i32 = 0x4b57;

    pub struct GlobalHotkey {
        active: bool,
        quick: bool,
    }

    impl GlobalHotkey {
        pub fn register() -> Self {
            let modifiers = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
            let active = unsafe { RegisterHotKey(null_mut(), LOCK_ID, modifiers, 'L' as u32) } != 0;
            let quick = unsafe { RegisterHotKey(null_mut(), QUICK_ID, modifiers, 'Q' as u32) } != 0;
            Self { active, quick }
        }

        fn drain(&self, id: i32) -> bool {
            if !self.active && !self.quick {
                return false;
            }
            let mut pressed = false;
            unsafe {
                let mut message: MSG = zeroed();
                while PeekMessageW(&mut message, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 {
                    if message.message == WM_HOTKEY && message.wParam == id as usize {
                        pressed = true;
                    }
                }
            }
            pressed
        }

        /// Returns true once when the lock hotkey is pressed.
        pub fn pressed(&self) -> bool {
            self.active && self.drain(LOCK_ID)
        }

        /// Returns true once when the quick-search hotkey is pressed.
        pub fn quick_pressed(&self) -> bool {
            self.quick && self.drain(QUICK_ID)
        }
    }

    impl Drop for GlobalHotkey {
        fn drop(&mut self) {
            unsafe {
                if self.active {
                    UnregisterHotKey(null_mut(), LOCK_ID);
                }
                if self.quick {
                    UnregisterHotKey(null_mut(), QUICK_ID);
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
        pub fn quick_pressed(&self) -> bool {
            false
        }
    }
}

pub use imp::GlobalHotkey;
