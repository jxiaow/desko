//! Accept the Windows installer's request to save and exit through the usual UI.

#[cfg(windows)]
pub(crate) fn listen(app: tauri::AppHandle) {
    use tauri::Emitter;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};

    let name: Vec<u16> = format!(r"Local\{}.installer-quit", app.config().identifier)
        .encode_utf16()
        .chain([0])
        .collect();
    std::thread::spawn(move || {
        // An auto-reset event lets the installer retry if a save failed.
        let Ok(event) = (unsafe { CreateEventW(None, false, false, PCWSTR(name.as_ptr())) }) else {
            return;
        };
        while unsafe { WaitForSingleObject(event, INFINITE) } == WAIT_OBJECT_0 {
            let handle = app.clone();
            if app.run_on_main_thread(move || {
                super::show_main_window(&handle);
                let _ = handle.emit_to("main", "installer-quit", ());
            }).is_err() {
                break;
            }
        }
        let _ = unsafe { CloseHandle(event) };
    });
}
