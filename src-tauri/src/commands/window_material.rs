#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
static MICA_ACTIVE: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
static MICA_DARK: AtomicBool = AtomicBool::new(false);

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

/// 锁屏解锁等系统会话恢复事件后，在主线程重申当前 Mica 与暗色 DWM 属性，
/// 避免桌面切换/合成重建后标题栏、侧边栏等透明外壳退化为白色。
#[cfg(windows)]
pub fn reapply_on_resume(app: &tauri::AppHandle) {
    use tauri::Manager;

    if !MICA_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let win = window.clone();
    let _ = window.run_on_main_thread(move || {
        if MICA_ACTIVE.load(Ordering::Relaxed) {
            let dark = MICA_DARK.load(Ordering::Relaxed);
            configure_mica(&win, true, dark);
        }
    });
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
    use tauri::{window::Color, Theme};
    use windows::Win32::Foundation::HWND as Win32Hwnd;

    let Ok(hwnd) = window.hwnd() else {
        return false;
    };
    let win_hwnd = Win32Hwnd(hwnd.0);

    // 显式锁定 Tao 的 preferred_theme，阻止系统广播 WM_SETTINGCHANGE（休眠/锁屏唤醒常见）时
    // Tao 按系统浅色主题把 DWMWA_USE_IMMERSIVE_DARK_MODE 覆盖回 0。
    let _ = window.set_theme(Some(if dark { Theme::Dark } else { Theme::Light }));
    MICA_DARK.store(dark, Ordering::Relaxed);

    let applied = enabled
        && window_vibrancy::apply_mica(window, Some(dark)).is_ok()
        && mica_caption::install(win_hwnd)
        && mica_caption::extend_frame(win_hwnd, true)
        // DWM needs a black client surface underneath the transparent WebView2.
        && window
            .set_background_color(Some(Color(0, 0, 0, 0)))
            .is_ok();
    MICA_ACTIVE.store(applied, Ordering::Relaxed);

    if applied {
        // set_theme 在窗口失焦时会直接发 WM_NCACTIVATE(0) 给 DefWindowProcW；补一次激活态保住暗色 Mica。
        mica_caption::keep_active_backdrop(win_hwnd);
    } else {
        let _ = window_vibrancy::clear_mica(window);
        mica_caption::extend_frame(win_hwnd, false);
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
    use std::ffi::c_void;
    use std::sync::atomic::Ordering;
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
    const WM_SETTINGCHANGE: u32 = 0x001A;
    const WM_POWERBROADCAST: u32 = 0x0218;
    const WM_THEMECHANGED: u32 = 0x031A;
    const WM_DWMCOMPOSITIONCHANGED: u32 = 0x031E;
    const PBT_APMRESUMESUSPEND: usize = 0x0007;
    const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMWA_MICA_EFFECT: u32 = 1029;
    const DWMSBT_MAINWINDOW: u32 = 2;

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmExtendFrameIntoClientArea(hwnd: HWND, margins: *const [i32; 4]) -> i32;
        fn DwmSetWindowAttribute(
            hwnd: HWND,
            attribute: u32,
            pv_attribute: *const c_void,
            cb_attribute: u32,
        ) -> i32;
    }

    pub fn extend_frame(hwnd: HWND, full: bool) -> bool {
        let margins = if full { [-1; 4] } else { [0; 4] };
        unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) >= 0 }
    }

    pub fn keep_active_backdrop(hwnd: HWND) {
        if !unsafe { IsIconic(hwnd).as_bool() } {
            let _ = unsafe { DefWindowProcW(hwnd, WM_NCACTIVATE, WPARAM(1), LPARAM(0)) };
        }
    }

    fn reapply_dwm_mica(hwnd: HWND) {
        if !super::MICA_ACTIVE.load(Ordering::Relaxed) {
            return;
        }
        let dark: u32 = super::MICA_DARK.load(Ordering::Relaxed).into();
        let backdrop = DWMSBT_MAINWINDOW;
        let legacy_mica: u32 = 1;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            if DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&backdrop as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            ) < 0
            {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_MICA_EFFECT,
                    (&legacy_mica as *const u32).cast(),
                    std::mem::size_of::<u32>() as u32,
                );
            }
        }
        extend_frame(hwnd, true);
        keep_active_backdrop(hwnd);
    }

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
        } else if matches!(
            message,
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOMPOSITIONCHANGED
        ) || (message == WM_POWERBROADCAST
            && matches!(wparam.0, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND))
        {
            reapply_dwm_mica(hwnd);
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
