use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// Whether AppKit may terminate the process right away (set by the app each frame).
static ALLOW_TERMINATE: AtomicBool = AtomicBool::new(false);
/// Set when the user pressed Cmd+Q / chose Quit while termination was not yet allowed.
static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn set_allow_terminate(allow: bool) {
    ALLOW_TERMINATE.store(allow, Ordering::SeqCst);
}

pub fn take_quit_request() -> bool {
    QUIT_REQUESTED.swap(false, Ordering::SeqCst)
}

fn request_repaint() {
    if let Ok(guard) = repaint_slot().lock() {
        if let Some(ctx) = guard.as_ref() {
            ctx.request_repaint();
        }
    }
}

/// Called from AppKit `applicationShouldTerminate:`. Returns 1 to quit now, 0 to defer
/// to the in-app quit flow (which closes the window itself once everything is safe).
#[no_mangle]
pub extern "C" fn velopad_should_terminate() -> std::os::raw::c_int {
    if ALLOW_TERMINATE.load(Ordering::SeqCst) {
        1
    } else {
        QUIT_REQUESTED.store(true, Ordering::SeqCst);
        request_repaint();
        0
    }
}

static PENDING_FILES: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();
static REPAINT_CTX: OnceLock<Mutex<Option<egui::Context>>> = OnceLock::new();

fn queue() -> &'static Mutex<Vec<PathBuf>> {
    PENDING_FILES.get_or_init(|| Mutex::new(Vec::new()))
}

fn repaint_slot() -> &'static Mutex<Option<egui::Context>> {
    REPAINT_CTX.get_or_init(|| Mutex::new(None))
}

pub fn register_egui_context(ctx: egui::Context) {
    if let Ok(mut guard) = repaint_slot().lock() {
        *guard = Some(ctx);
    }
}

#[allow(dead_code)]
pub fn push_open_path(path: PathBuf) {
    if let Ok(mut guard) = queue().lock() {
        guard.push(path);
    }
    request_repaint();
}

pub fn drain_pending_open_paths() -> Vec<PathBuf> {
    if let Ok(mut guard) = queue().lock() {
        std::mem::take(&mut *guard)
    } else {
        Vec::new()
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use std::ffi::{CStr, CString};
    use std::os::raw::{c_char, c_int};

    extern "C" {
        fn velopad_install_macos_open_handler();
        fn velopad_attach_delegate_open_methods();
        fn velopad_reveal_in_finder(utf8_path: *const c_char);
        fn velopad_trash_file(utf8_path: *const c_char) -> c_int;
        fn velopad_detect_macos_lang(buf: *mut c_char, buf_len: c_int);
        fn velopad_copy_rich_clipboard(
            rtf_utf8: *const c_char,
            rtf_len: usize,
            html_utf8: *const c_char,
            html_len: usize,
            plain_utf8: *const c_char,
            plain_len: usize,
        ) -> c_int;
    }

    #[no_mangle]
    pub extern "C" fn velopad_on_macos_open_file(path: *const c_char) {
        if path.is_null() {
            return;
        }
        let cstr = unsafe { CStr::from_ptr(path) };
        if let Ok(s) = cstr.to_str() {
            push_open_path(PathBuf::from(s));
        }
    }

    pub fn install_open_handler() {
        unsafe {
            velopad_install_macos_open_handler();
        }
    }

    pub fn attach_delegate_open_methods() {
        unsafe {
            velopad_attach_delegate_open_methods();
        }
    }

    pub fn reveal_in_finder(path: &Path) {
        if let Some(s) = path.to_str() {
            if let Ok(cs) = CString::new(s) {
                unsafe {
                    velopad_reveal_in_finder(cs.as_ptr());
                }
            }
        }
    }

    pub fn trash_file(path: &Path) -> bool {
        if let Some(s) = path.to_str() {
            if let Ok(cs) = CString::new(s) {
                return unsafe { velopad_trash_file(cs.as_ptr()) != 0 };
            }
        }
        false
    }

    pub fn detect_system_lang() -> Option<String> {
        let mut buf = [0i8; 64];
        unsafe {
            velopad_detect_macos_lang(buf.as_mut_ptr() as *mut c_char, buf.len() as c_int);
        }
        let s = unsafe { CStr::from_ptr(buf.as_ptr() as *const c_char) }
            .to_string_lossy()
            .into_owned();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    pub fn copy_rich_clipboard(rtf: &str, html: &str, plain: &str) -> bool {
        let ok = unsafe {
            velopad_copy_rich_clipboard(
                rtf.as_ptr() as *const c_char,
                rtf.len(),
                html.as_ptr() as *const c_char,
                html.len(),
                plain.as_ptr() as *const c_char,
                plain.len(),
            )
        };
        ok != 0
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::*;

    pub fn install_open_handler() {}

    pub fn attach_delegate_open_methods() {}

    pub fn reveal_in_finder(_path: &Path) {}

    pub fn trash_file(path: &Path) -> bool {
        std::fs::remove_file(path).is_ok()
    }

    pub fn detect_system_lang() -> Option<String> {
        std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LANG"))
            .ok()
    }

    pub fn copy_rich_clipboard(_rtf: &str, _html: &str, plain: &str) -> bool {
        if let Ok(mut cb) = arboard::Clipboard::new() {
            return cb.set_text(plain.to_string()).is_ok();
        }
        false
    }
}

pub fn install_open_handler() {
    imp::install_open_handler();
}

pub fn attach_delegate_open_methods() {
    imp::attach_delegate_open_methods();
}

pub fn reveal_in_finder(path: &Path) {
    imp::reveal_in_finder(path);
}

pub fn trash_file(path: &Path) -> bool {
    imp::trash_file(path)
}

pub fn detect_system_lang() -> Option<String> {
    imp::detect_system_lang()
}

/// Write RTF + HTML + plain text simultaneously to the system clipboard (macOS NSPasteboard).
pub fn copy_rich_clipboard(rtf: &str, html: &str, plain: &str) -> bool {
    imp::copy_rich_clipboard(rtf, html, plain)
}
