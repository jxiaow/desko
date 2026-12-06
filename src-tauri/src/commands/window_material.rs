#[tauri::command]
pub async fn set_window_material(
    window: tauri::WebviewWindow,
    system: bool,
    dark: bool,
) -> Option<String> {
    if window.label() != "main" {
        return None;
    }

    #[cfg(windows)]
    {
        if configure_mica_on_main_thread(window.clone(), system, dark).await && system {
            return Some("mica".into());
        }
        if system {
            return tauri::async_runtime::spawn_blocking(wallpaper_thumbnail)
                .await
                .ok()
                .flatten();
        }
    }
    #[cfg(not(windows))]
    let _ = (system, dark);
    None
}

#[cfg(windows)]
async fn configure_mica_on_main_thread(
    window: tauri::WebviewWindow,
    enabled: bool,
    dark: bool,
) -> bool {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let win = window.clone();
    if window
        .run_on_main_thread(move || {
            let _ = tx.send(configure_mica(&win, enabled, dark));
        })
        .is_err()
    {
        return false;
    }
    rx.await.unwrap_or(false)
}

#[cfg(windows)]
fn configure_mica(window: &tauri::WebviewWindow, enabled: bool, dark: bool) -> bool {
    use tauri::window::Color;
    use windows::Win32::Foundation::HWND as Win32Hwnd;
    use windows_webview::Win32::Foundation::HWND;

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmExtendFrameIntoClientArea(hwnd: HWND, margins: *const [i32; 4]) -> i32;
    }

    let Ok(hwnd) = window.hwnd() else {
        return false;
    };
    let win_hwnd = Win32Hwnd(hwnd.0);
    let applied = enabled
        && window_vibrancy::apply_mica(window, Some(dark)).is_ok()
        && mica_caption::install(win_hwnd)
        && unsafe { DwmExtendFrameIntoClientArea(hwnd, &[-1; 4]) >= 0 }
        // DWM needs a black client surface underneath the transparent WebView2.
        && window
            .set_background_color(Some(Color(0, 0, 0, 0)))
            .is_ok();
    if !applied {
        let _ = window_vibrancy::clear_mica(window);
        unsafe {
            DwmExtendFrameIntoClientArea(hwnd, &[0; 4]);
        }
        mica_caption::remove(win_hwnd);
        let base = if dark {
            Color(24, 24, 27, 255)
        } else {
            Color(255, 255, 255, 255)
        };
        let _ = window.set_background_color(Some(base));
    }
    applied
}

#[cfg(windows)]
mod mica_caption {
    use windows::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Shell::{DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                DefWindowProcW, GetWindowLongW, IsIconic, IsZoomed, SetWindowLongW, SetWindowPos,
                GWL_STYLE, SIZE_MAXIMIZED, SIZE_RESTORED, STYLESTRUCT, SWP_FRAMECHANGED,
                SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
                WM_NCACTIVATE, WM_NCDESTROY, WM_SIZE, WM_STYLECHANGING, WS_MAXIMIZE, WS_SYSMENU,
            },
        },
    };

    const SUBCLASS_ID: usize = 1;

    pub fn install(hwnd: HWND) -> bool {
        if unsafe { GetWindowSubclass(hwnd, Some(window_proc), SUBCLASS_ID, None) }.as_bool() {
            return true;
        }
        let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
        let menu = (style & WS_SYSMENU.0) as usize;
        if !unsafe { SetWindowSubclass(hwnd, Some(window_proc), SUBCLASS_ID, menu) }.as_bool() {
            return false;
        }
        sync_style(hwnd, menu as u32, unsafe { IsZoomed(hwnd).as_bool() });
        true
    }

    pub fn remove(hwnd: HWND) {
        let mut menu = 0;
        if unsafe { GetWindowSubclass(hwnd, Some(window_proc), SUBCLASS_ID, Some(&mut menu)) }
            .as_bool()
        {
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(window_proc), SUBCLASS_ID) };
            sync_style(hwnd, menu as u32, false);
        }
    }

    fn sync_style(hwnd: HWND, menu: u32, maximized: bool) {
        let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
        let next = if maximized { style & !menu } else { style | menu };
        if style != next && unsafe { SetWindowLongW(hwnd, GWL_STYLE, next as i32) } != 0 {
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED
                        | SWP_NOACTIVATE
                        | SWP_NOMOVE
                        | SWP_NOSIZE
                        | SWP_NOOWNERZORDER
                        | SWP_NOZORDER,
                )
            };
        }
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        id: usize,
        menu: usize,
    ) -> LRESULT {
        if message == WM_NCACTIVATE && wparam.0 == 0 && !unsafe { IsIconic(hwnd).as_bool() } {
            // Let Tao record deactivation without repainting the frame.
            let _ = unsafe { DefSubclassProc(hwnd, message, wparam, LPARAM(-1)) };
            // Keep the tinted backdrop in DWM without retaining input focus.
            let _ = unsafe { DefWindowProcW(hwnd, message, WPARAM(1), LPARAM(0)) };
            return LRESULT(1);
        }
        // Tao can write the system menu back after WM_SIZE. Strip it from the
        // incoming maximized style before DWM can paint a second set of buttons.
        if message == WM_STYLECHANGING && wparam.0 as i32 == GWL_STYLE.0 {
            let style = unsafe { &mut *(lparam.0 as *mut STYLESTRUCT) };
            if style.styleNew & WS_MAXIMIZE.0 != 0 {
                style.styleNew &= !(menu as u32);
            } else if style.styleOld & WS_MAXIMIZE.0 != 0 {
                style.styleNew |= menu as u32;
            }
        } else if message == WM_NCDESTROY {
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(window_proc), id) };
        }
        let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
        if message == WM_SIZE && matches!(wparam.0 as u32, SIZE_MAXIMIZED | SIZE_RESTORED) {
            sync_style(hwnd, menu as u32, unsafe { IsZoomed(hwnd).as_bool() });
        }
        result
    }
}

#[cfg(windows)]
fn wallpaper_thumbnail() -> Option<String> {
    use std::os::windows::process::CommandExt;

    // Read the current user's wallpaper and send only the downsampled image to the main WebView.
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$path = (Get-ItemProperty 'HKCU:\Control Panel\Desktop' -Name WallPaper).WallPaper
if (-not [System.IO.File]::Exists($path)) { exit 1 }
$image = [System.Drawing.Image]::FromFile($path)
$scale = [Math]::Min(1, 320 / [Math]::Max($image.Width, $image.Height))
$width = [Math]::Max(1, [int]($image.Width * $scale))
$height = [Math]::Max(1, [int]($image.Height * $scale))
$thumbnail = $image.GetThumbnailImage($width, $height, $null, [IntPtr]::Zero)
$stream = New-Object System.IO.MemoryStream
$thumbnail.Save($stream, [System.Drawing.Imaging.ImageFormat]::Jpeg)
[Console]::Write([Convert]::ToBase64String($stream.ToArray()))
"#;
    let output = std::process::Command::new("powershell.exe")
        .creation_flags(0x0800_0000)
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.is_empty() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}
