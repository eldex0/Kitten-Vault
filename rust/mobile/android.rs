//! NativeActivity entry point for Android.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use eframe::egui;
use jni::objects::JObject;
use jni::{JValue, JavaVM, jni_sig, jni_str};

use super::MobileApp;

/// Raw `JavaVM` and JNI global reference to the Activity, both owned by the
/// `AndroidApp` that eframe keeps for the event loop. Zero until `android_main`
/// runs; overwritten if Android starts a new `android_main` for a new Activity.
static VM: AtomicUsize = AtomicUsize::new(0);
static ACTIVITY: AtomicUsize = AtomicUsize::new(0);

/// Clone of the running `AndroidApp`, used for window flags and for tasks that
/// must run on the Java main thread (window changes, starting an Intent).
static APP: OnceLock<Mutex<Option<android_activity::AndroidApp>>> = OnceLock::new();

fn app_slot() -> &'static Mutex<Option<android_activity::AndroidApp>> {
    APP.get_or_init(|| Mutex::new(None))
}

fn running_app() -> Option<android_activity::AndroidApp> {
    app_slot().lock().ok().and_then(|guard| guard.clone())
}

/// Copies `text` to the Android system clipboard (`ClipData.newPlainText` +
/// `ClipboardManager.setPrimaryClip`). Returns `false` when the handles are
/// missing or a JNI call fails.
pub(crate) fn set_clipboard(label: &str, text: &str) -> bool {
    set_clip_text(label, text)
}

/// Replaces the clipboard content with an empty text clip, which effectively
/// clears it on every supported Android version.
pub(crate) fn clear_clipboard() -> bool {
    set_clip_text("", "")
}

fn set_clip_text(label: &str, text: &str) -> bool {
    let vm_ptr = VM.load(Ordering::Relaxed);
    let activity_ptr = ACTIVITY.load(Ordering::Relaxed);
    if vm_ptr == 0 || activity_ptr == 0 {
        return false;
    }
    // SAFETY: both pointers come from the `AndroidApp` held by eframe and stay
    // valid while it runs. `with_local_frame` releases every local reference.
    let vm = unsafe { JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) };
    vm.with_local_frame(24, |env| -> Result<(), jni::errors::Error> {
        let raw = activity_ptr as jni::sys::jobject;
        // The global reference belongs to `AndroidApp`: only borrow it.
        let activity = unsafe { env.as_cast_raw::<JObject>(&raw)? };
        let activity: &JObject = &activity;
        let service_name = env.new_string("clipboard")?;
        let manager = env
            .call_method(
                activity,
                jni_str!("getSystemService"),
                jni_sig!((java.lang.String) -> java.lang.Object),
                &[JValue::Object(service_name.as_ref())],
            )?
            .l()?;
        let label = env.new_string(label)?;
        let text = env.new_string(text)?;
        let clip_class = env.find_class(jni_str!("android/content/ClipData"))?;
        let clip = env
            .call_static_method(
                clip_class,
                jni_str!("newPlainText"),
                jni_sig!((java.lang.CharSequence, java.lang.CharSequence) -> android.content.ClipData),
                &[
                    JValue::Object(label.as_ref()),
                    JValue::Object(text.as_ref()),
                ],
            )?
            .l()?;
        env.call_method(
            &manager,
            jni_str!("setPrimaryClip"),
            jni_sig!((android.content.ClipData) -> void),
            &[JValue::Object(&clip)],
        )?;
        Ok(())
    })
    .is_ok()
}

/// Runs `task` on the Java main thread from a short-lived helper thread.
///
/// The egui update runs inside winit's Android event loop callback, where
/// `AndroidApp::poll_events` already holds a read lock on the app state:
/// calling `run_on_java_main_thread` or `set_window_flags` there would block.
fn on_java_main_thread(task: impl FnOnce(android_activity::AndroidApp) + Send + 'static) {
    let Some(app) = running_app() else {
        return;
    };
    std::thread::spawn(move || {
        let inner = app.clone();
        app.run_on_java_main_thread(Box::new(move || task(inner)));
    });
}

/// Sets or clears the Android `FLAG_SECURE` window flag, which blocks
/// screenshots and screen recording of the Activity.
pub(crate) fn set_secure_screen(enabled: bool) -> bool {
    if running_app().is_none() {
        return false;
    }
    on_java_main_thread(move |app| {
        if !set_secure_jni(&app, enabled) {
            eprintln!("set_secure_screen failed");
        }
    });
    true
}

fn set_secure_jni(app: &android_activity::AndroidApp, enabled: bool) -> bool {
    // SAFETY: the pointers come from `AndroidApp`; it stays alive in the
    // closure until this call returns. Runs on the Java main thread.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let activity_ptr = app.activity_as_ptr();
    vm.with_local_frame(16, |env| -> Result<(), jni::errors::Error> {
        let raw = activity_ptr as jni::sys::jobject;
        let activity = unsafe { env.as_cast_raw::<JObject>(&raw)? };
        let activity: &JObject = &activity;
        let window = env
            .call_method(
                activity,
                jni_str!("getWindow"),
                jni_sig!(() -> android.view.Window),
                &[],
            )?
            .l()?;
        // WindowManager.LayoutParams.FLAG_SECURE.
        const FLAG_SECURE: i32 = 0x0000_2000;
        if enabled {
            env.call_method(
                &window,
                jni_str!("setFlags"),
                jni_sig!((jint, jint) -> void),
                &[JValue::Int(FLAG_SECURE), JValue::Int(FLAG_SECURE)],
            )?;
        } else {
            env.call_method(
                &window,
                jni_str!("clearFlags"),
                jni_sig!((jint) -> void),
                &[JValue::Int(FLAG_SECURE)],
            )?;
        }
        Ok(())
    })
    .is_ok()
}

/// Opens `url` in the system browser through `Intent.ACTION_VIEW`. The Intent
/// is started on the Java main thread, as Android requires for Activities.
pub(crate) fn open_url(url: &str) -> bool {
    if running_app().is_none() {
        return false;
    }
    let url = url.to_owned();
    on_java_main_thread(move |app| {
        if !open_url_jni(&app, &url) {
            eprintln!("open_url failed");
        }
    });
    true
}

fn open_url_jni(app: &android_activity::AndroidApp, url: &str) -> bool {
    let vm_ptr = app.vm_as_ptr();
    let activity_ptr = app.activity_as_ptr();
    // SAFETY: the pointers come from `AndroidApp`; it stays alive in the
    // closure until this call returns.
    let vm = unsafe { JavaVM::from_raw(vm_ptr.cast()) };
    vm.with_local_frame(24, |env| -> Result<(), jni::errors::Error> {
        let raw = activity_ptr as jni::sys::jobject;
        let activity = unsafe { env.as_cast_raw::<JObject>(&raw)? };
        let activity: &JObject = &activity;
        let url_string = env.new_string(url)?;
        let uri_class = env.find_class(jni_str!("android/net/Uri"))?;
        let uri = env
            .call_static_method(
                uri_class,
                jni_str!("parse"),
                jni_sig!((java.lang.String) -> android.net.Uri),
                &[JValue::Object(url_string.as_ref())],
            )?
            .l()?;
        let action = env.new_string("android.intent.action.VIEW")?;
        let intent = env.new_object(
            jni_str!("android/content/Intent"),
            jni_sig!((java.lang.String, android.net.Uri) -> void),
            &[JValue::Object(action.as_ref()), JValue::Object(&uri)],
        )?;
        // Browsers only declare CATEGORY_BROWSABLE for https links.
        let category = env.new_string("android.intent.category.BROWSABLE")?;
        env.call_method(
            &intent,
            jni_str!("addCategory"),
            jni_sig!((java.lang.String) -> android.content.Intent),
            &[JValue::Object(category.as_ref())],
        )?;
        env.call_method(
            activity,
            jni_str!("startActivity"),
            jni_sig!((android.content.Intent) -> void),
            &[JValue::Object(&intent)],
        )?;
        Ok(())
    })
    .is_ok()
}

/// `android-activity` calls this function on its own main-loop thread.
#[unsafe(no_mangle)]
pub fn android_main(app: android_activity::AndroidApp) {
    VM.store(app.vm_as_ptr() as usize, Ordering::Relaxed);
    ACTIVITY.store(app.activity_as_ptr() as usize, Ordering::Relaxed);
    if let Ok(mut slot) = app_slot().lock() {
        *slot = Some(app.clone());
    }
    let data_dir: PathBuf = app
        .internal_data_path()
        .unwrap_or_else(|| PathBuf::from("."));
    let options = eframe::NativeOptions {
        android_app: Some(app),
        viewport: egui::ViewportBuilder::default().with_title("Kitten Vault"),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Kitten Vault",
        options,
        Box::new(move |creation| Ok(Box::new(MobileApp::new(creation, data_dir)))),
    );
    VM.store(0, Ordering::Relaxed);
    ACTIVITY.store(0, Ordering::Relaxed);
    if let Ok(mut slot) = app_slot().lock() {
        *slot = None;
    }
}
