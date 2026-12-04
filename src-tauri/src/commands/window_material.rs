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
        if configure_mica(&window, system, dark) && system {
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
fn configure_mica(window: &tauri::WebviewWindow, enabled: bool, dark: bool) -> bool {
    use tauri::window::Color;
    use windows_webview::Win32::Foundation::HWND;

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmExtendFrameIntoClientArea(hwnd: HWND, margins: *const [i32; 4]) -> i32;
    }

    let Ok(hwnd) = window.hwnd() else {
        return false;
    };
    let applied = enabled
        && window_vibrancy::apply_mica(window, Some(dark)).is_ok()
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
        let base = if dark {
            Color(18, 20, 26, 255)
        } else {
            Color(255, 255, 255, 255)
        };
        let _ = window.set_background_color(Some(base));
    }
    applied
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
