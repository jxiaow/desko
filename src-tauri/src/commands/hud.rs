use chrono::{Duration, Local, TimeZone};
use codex_core::models::codex::{
    CodexAccount, CodexAuthMode, CodexQuota, CodexQuotaErrorInfo,
};
use codex_core::modules::{codex_account, codex_quota, codex_session_manager};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::{
    menu::{Menu, MenuItem},
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Runtime, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

use crate::{services::antigravity as agy, AppState};

const HUD_LABEL: &str = "codex-hud";
const MAIN_LABEL: &str = "main";
const HUD_URL: &str = "hud.html";
// Match the sprite dimensions plus the HUD webview's 4 px padding on each side.
const HUD_WIDTH: f64 = 156.0;
const HUD_EXPANDED_WIDTH: f64 = 412.0;
const HUD_HEIGHT: f64 = 70.0;
const HUD_EXPANDED_HEIGHT: f64 = 288.0;
const HUD_MARGIN: i32 = 24;
const POSITION_KEY: &str = "codex_hud_position";
const ALWAYS_ON_TOP_KEY: &str = "codex_hud_always_on_top";
const MENU_TOGGLE_TOP: &str = "hud-toggle-top";
const MENU_SETTINGS: &str = "hud-settings";
const MENU_HIDE: &str = "hud-hide";

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct HudPosition {
    x: i32,
    y: i32,
}

#[derive(Default)]
pub struct HudPlacement(Mutex<HudWindowPlacement>);

#[derive(Default)]
struct HudWindowPlacement {
    position: Option<PhysicalPosition<i32>>,
    #[cfg(not(windows))]
    compact_origin: Option<PhysicalPosition<i32>>,
    #[cfg(windows)]
    compact_offset: (i32, i32),
    #[cfg(windows)]
    expanded: bool,
    #[cfg(windows)]
    region_scale: Option<f64>,
}

fn read_saved_position(state: &AppState) -> Option<PhysicalPosition<i32>> {
    let db = state.db.lock().ok()?;
    let raw = db.get_meta(POSITION_KEY).ok().flatten()?;
    let position: HudPosition = serde_json::from_str(&raw).ok()?;
    Some(PhysicalPosition::new(position.x, position.y))
}

fn hud_is_always_on_top<R: Runtime>(window: &tauri::Window<R>) -> Result<bool, String> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongW, GWL_EXSTYLE, WS_EX_TOPMOST};

        let hwnd = HWND(window.hwnd().map_err(|err| err.to_string())?.0);
        let style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
        Ok(style & WS_EX_TOPMOST.0 != 0)
    }
    #[cfg(not(windows))]
    window.is_always_on_top().map_err(|err| err.to_string())
}

fn apply_hud_always_on_top<R: Runtime>(
    window: &tauri::Window<R>,
    enabled: bool,
) -> Result<(), String> {
    window.set_always_on_top(enabled).map_err(|err| err.to_string())?;
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        };

        // Tao 在状态位没有变化时会跳过层级更新，也不会返回 SetWindowPos 的错误。
        let hwnd = HWND(window.hwnd().map_err(|err| err.to_string())?.0);
        let insert_after = if enabled { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            SetWindowPos(
                hwnd,
                Some(insert_after),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            )
        }
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

fn toggle_hud_always_on_top<R: Runtime>(window: &tauri::Window<R>) -> Result<(), String> {
    let previous = hud_is_always_on_top(window)?;
    let enabled = !previous;
    if let Err(err) = apply_hud_always_on_top(window, enabled) {
        let _ = apply_hud_always_on_top(window, previous);
        return Err(err);
    }

    let state = window.state::<AppState>();
    let saved = state
        .db
        .lock()
        .map_err(|err| err.to_string())
        .and_then(|db| {
            db.set_meta(ALWAYS_ON_TOP_KEY, if enabled { "true" } else { "false" })
                .map_err(|err| err.to_string())
        });
    if saved.is_err() {
        let _ = apply_hud_always_on_top(window, previous);
    }
    saved
}

fn clamp_to_monitor(
    position: PhysicalPosition<i32>,
    work_area: &tauri::PhysicalRect<i32, u32>,
    size: PhysicalSize<u32>,
) -> PhysicalPosition<i32> {
    let max_offset = |total: u32, used: u32| {
        i32::try_from(total.saturating_sub(used)).unwrap_or(i32::MAX)
    };
    let origin = work_area.position;
    let max_x = origin.x.saturating_add(max_offset(work_area.size.width, size.width));
    let max_y = origin.y.saturating_add(max_offset(work_area.size.height, size.height));
    PhysicalPosition::new(position.x.clamp(origin.x, max_x), position.y.clamp(origin.y, max_y))
}

fn compact_size(scale: f64) -> PhysicalSize<u32> {
    tauri::LogicalSize::new(HUD_WIDTH, HUD_HEIGHT).to_physical(scale)
}

fn place_hud_window<R: Runtime>(
    app: &AppHandle<R>,
    window: &WebviewWindow<R>,
    saved: Option<PhysicalPosition<i32>>,
) -> Result<(), String> {
    let saved_monitor = saved
        .map(|point| app.monitor_from_point(f64::from(point.x), f64::from(point.y)))
        .transpose()
        .map_err(|err| err.to_string())?
        .flatten();
    let (monitor, saved) = if let Some(monitor) = saved_monitor {
        (Some(monitor), saved)
    } else {
        (app.primary_monitor().map_err(|err| err.to_string())?, None)
    };
    let Some(monitor) = monitor else {
        return Ok(());
    };
    let work_area = monitor.work_area();
    let size = compact_size(monitor.scale_factor());
    let margin = (HUD_MARGIN as f64 * monitor.scale_factor()).round() as i32;
    let x = work_area.position.x
        + i32::try_from(work_area.size.width)
            .map_err(|_| "显示器宽度超出范围".to_string())?
        - size.width as i32
        - margin;
    let y = work_area.position.y
        + i32::try_from(work_area.size.height)
            .map_err(|_| "显示器高度超出范围".to_string())?
        - size.height as i32
        - margin;

    let anchor = clamp_to_monitor(saved.unwrap_or(PhysicalPosition::new(x, y)), work_area, size);
    #[cfg(windows)]
    return place_fixed_hud(window, anchor, work_area, monitor.scale_factor()).map(|_| ());
    #[cfg(not(windows))]
    window.set_position(anchor).map_err(|err| err.to_string())
}

#[cfg(windows)]
fn set_hud_region<R: Runtime>(
    window: &WebviewWindow<R>,
    compact: Option<(i32, i32)>,
    scale: f64,
) -> Result<(), String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn};

    let hwnd = HWND(window.hwnd().map_err(|err| err.to_string())?.0);
    let region = compact.map(|(x, y)| {
        let size = compact_size(scale);
        unsafe { CreateRectRgn(x, y, x + size.width as i32, y + size.height as i32) }
    });
    if region.is_some_and(|region| region.is_invalid()) {
        return Err("无法创建挂件区域".to_owned());
    }
    if unsafe { SetWindowRgn(hwnd, region, true) } != 0 {
        // The window owns the region after a successful call.
        return Ok(());
    }
    if let Some(region) = region {
        unsafe {
            let _ = DeleteObject(region.into());
        }
    }
    Err("无法设置挂件区域".to_owned())
}

#[cfg(windows)]
fn place_fixed_hud<R: Runtime>(
    window: &WebviewWindow<R>,
    anchor: PhysicalPosition<i32>,
    work_area: &tauri::PhysicalRect<i32, u32>,
    scale: f64,
) -> Result<HudExpansionOffset, String> {
    let (position, offset) = fixed_hud_geometry(anchor, work_area, scale);
    let state = window.state::<HudPlacement>();
    let (moved, region_changed) = {
        let mut placement = state.0.lock().map_err(|err| err.to_string())?;
        let moved = placement.position != Some(position);
        let region_changed = placement.compact_offset != offset || placement.region_scale != Some(scale);
        placement.position = Some(position);
        placement.compact_offset = offset;
        (moved, region_changed)
    };
    if moved {
        // Move only when placing the window or re-anchoring after a drag.
        // Resizing the transparent WebView2 surface during hover drops a frame.
        window.set_position(position).map_err(|err| err.to_string())?;
    }
    if region_changed {
        set_hud_region(window, Some(offset), scale)?;
        state.0.lock().map_err(|err| err.to_string())?.region_scale = Some(scale);
    }
    Ok(HudExpansionOffset::from_physical(offset, scale))
}

#[cfg(windows)]
fn fixed_hud_geometry(
    anchor: PhysicalPosition<i32>,
    work_area: &tauri::PhysicalRect<i32, u32>,
    scale: f64,
) -> (PhysicalPosition<i32>, (i32, i32)) {
    let size = tauri::LogicalSize::new(HUD_EXPANDED_WIDTH, HUD_EXPANDED_HEIGHT).to_physical(scale);
    let position = clamp_to_monitor(anchor, work_area, size);
    (position, (anchor.x - position.x, anchor.y - position.y))
}

#[cfg(windows)]
fn on_hud_moved(window: &WebviewWindow<impl Runtime>) -> Result<(), String> {
    let position = window.outer_position().map_err(|err| err.to_string())?;
    let monitor = window.current_monitor().map_err(|err| err.to_string())?;
    let scale = window.scale_factor().map_err(|err| err.to_string())?;
    let state = window.state::<HudPlacement>();
    let (target, anchor, offset) = {
        let mut placement = state.0.lock().map_err(|err| err.to_string())?;
        if placement.position == Some(position) {
            return Ok(());
        }
        if placement.expanded {
            placement.compact_offset = (0, 0);
        }
        let (x, y) = placement.compact_offset;
        let anchor = PhysicalPosition::new(position.x + x, position.y + y);
        let anchor = if let Some(monitor) = monitor {
            let size = if placement.expanded {
                tauri::LogicalSize::new(HUD_EXPANDED_WIDTH, HUD_EXPANDED_HEIGHT).to_physical(scale)
            } else {
                compact_size(scale)
            };
            clamp_to_monitor(anchor, monitor.work_area(), size)
        } else {
            anchor
        };
        let target = PhysicalPosition::new(anchor.x - x, anchor.y - y);
        placement.position = Some(target);
        (target, anchor, HudExpansionOffset::from_physical((x, y), scale))
    };
    if target != position {
        window.set_position(target).map_err(|err| err.to_string())?;
    }
    window.emit_to(HUD_LABEL, "codex-hud:drag-moved", serde_json::json!({
        "x": anchor.x, "y": anchor.y, "offset": offset,
    })).map_err(|err| err.to_string())
}

#[cfg(not(windows))]
fn on_hud_moved(window: &WebviewWindow<impl Runtime>) -> Result<(), String> {
    let position = window.outer_position().map_err(|err| err.to_string())?;
    let state = window.state::<HudPlacement>();
    let clamped = match window.current_monitor().map_err(|err| err.to_string())? {
        Some(monitor) => {
            let size = window.outer_size().map_err(|err| err.to_string())?;
            clamp_to_monitor(position, monitor.work_area(), size)
        }
        None => position,
    };
    {
        let mut placement = state.0.lock().map_err(|err| err.to_string())?;
        if placement.position == Some(position) {
            return Ok(());
        }
        placement.position = Some(clamped);
        placement.compact_origin = None;
    }
    if clamped != position {
        window.set_position(clamped).map_err(|err| err.to_string())?;
    }
    window
        .emit_to(HUD_LABEL, "codex-hud:drag-moved", HudPosition { x: clamped.x, y: clamped.y })
        .map_err(|err| err.to_string())
}

/// 隐藏挂件的唯一收口：先藏窗口，再由主窗口把 `codex_hud_enabled` 落回 false 并销毁。
/// Alt+F4 与设置里的显示开关保持一致。
fn dismiss_hud<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(HUD_LABEL) {
        let _ = window.hide();
    }
    let _ = app.emit_to(MAIN_LABEL, "codex-hud:request-close", ());
}

/// 挂件只该有自己的右键菜单，WebView2 那份（刷新/另存为/检查）得关掉。
#[cfg(windows)]
fn suppress_default_context_menu<R: Runtime>(window: &WebviewWindow<R>) {
    let _ = window.with_webview(|platform| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
        use windows_webview::core::Interface;
        if let Ok(core) = platform.controller().CoreWebView2() {
            if let Ok(settings) = core.Settings() {
                if let Ok(settings) = settings.cast::<ICoreWebView2Settings3>() {
                    let _ = settings.SetAreDefaultContextMenusEnabled(false);
                }
            }
        }
    });
}

fn create_hud_window<R: Runtime>(
    app: &AppHandle<R>,
    saved: Option<PhysicalPosition<i32>>,
    always_on_top: bool,
) -> Result<(), String> {
    #[cfg(windows)]
    let initial_size = (HUD_EXPANDED_WIDTH, HUD_EXPANDED_HEIGHT);
    #[cfg(not(windows))]
    let initial_size = (HUD_WIDTH, HUD_HEIGHT);
    let builder = WebviewWindowBuilder::new(app, HUD_LABEL, WebviewUrl::App(HUD_URL.into()))
        .title("桌面额度挂件")
        .inner_size(initial_size.0, initial_size.1)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(always_on_top)
        .visible(false)
        .focused(false);
    #[cfg(windows)]
    let builder = {
        let builder = builder.no_redirection_bitmap(true);
        // WebView2 windows sharing a user data directory need matching browser arguments.
        match app
            .config()
            .app
            .windows
            .iter()
            .find(|window| window.label == MAIN_LABEL)
            .and_then(|window| window.additional_browser_args.as_deref())
        {
            Some(args) => builder.additional_browser_args(args),
            None => builder,
        }
    };

    let window = builder
        .build()
        .map_err(|err| format!("无法创建挂件窗口：{err}"))?;

    *window.state::<HudPlacement>().0.lock().map_err(|err| err.to_string())? =
        HudWindowPlacement::default();

    if let Err(err) = place_hud_window(app, &window, saved) {
        let _ = window.destroy();
        return Err(err);
    }

    let app_for_close = app.clone();
    let window_for_close = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            dismiss_hud(&app_for_close);
        }
        WindowEvent::Moved(_) => {
            let _ = on_hud_moved(&window_for_close);
        }
        #[cfg(windows)]
        WindowEvent::ScaleFactorChanged { .. } => {
            let _ = fixed_hud_expanded(&window_for_close, None, false);
        }
        _ => {}
    });

    let app_for_menu = app.clone();
    window.on_menu_event(move |window, event| match event.id().as_ref() {
        MENU_TOGGLE_TOP => {
            if let Err(err) = toggle_hud_always_on_top(window) {
                eprintln!("[codex-hud] 切换窗口置顶失败：{err}");
            }
        }
        MENU_SETTINGS => {
            if let Some(main) = app_for_menu.get_webview_window(MAIN_LABEL) {
                let _ = main.show();
                let _ = main.unminimize();
                let _ = main.set_focus();
            }
            let _ = app_for_menu.emit_to(MAIN_LABEL, "codex-hud:open-settings", ());
        }
        MENU_HIDE => dismiss_hud(&app_for_menu),
        _ => {}
    });

    Ok(())
}

#[tauri::command]
pub async fn desko_hud_show(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<bool, String> {
    if app.get_webview_window(HUD_LABEL).is_some() {
        return Ok(false);
    }

    let saved = read_saved_position(&state);
    let always_on_top = state
        .db
        .lock()
        .ok()
        .and_then(|db| db.get_meta(ALWAYS_ON_TOP_KEY).ok().flatten())
        .as_deref() != Some("false");
    let app_for_main = app.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(create_hud_window(&app_for_main, saved, always_on_top));
    })
    .map_err(|err| err.to_string())?;

    rx.await
        .map_err(|_| "挂件窗口创建线程已退出".to_string())?
        .map(|_| true)
}

#[tauri::command]
pub fn desko_hud_reveal(
    app: AppHandle,
) -> Result<(), String> {
    let Some(window) = app.get_webview_window(HUD_LABEL) else {
        return Err("挂件窗口不存在".into());
    };
    #[cfg(windows)]
    fixed_hud_expanded(&window, Some(false), false)?;
    #[cfg(not(windows))]
    window
        .set_size(tauri::LogicalSize::new(HUD_WIDTH, HUD_HEIGHT))
        .map_err(|err| err.to_string())?;
    // 建窗那一刻 webview 还没就绪，亮相时才有 controller 可改
    #[cfg(windows)]
    suppress_default_context_menu(&window);
    window.show().map_err(|err| err.to_string())?;
    #[cfg(windows)]
    {
        let always_on_top = window.is_always_on_top().map_err(|err| err.to_string())?;
        apply_hud_always_on_top(&window.as_ref().window(), always_on_top)?;
    }
    Ok(())
}

#[tauri::command]
pub fn desko_hud_hide(app: AppHandle) -> Result<(), String> {
    let Some(window) = app.get_webview_window(HUD_LABEL) else {
        return Ok(());
    };
    window.hide().map_err(|err| err.to_string())
}

#[tauri::command]
pub fn desko_hud_destroy(app: AppHandle) -> Result<(), String> {
    let Some(window) = app.get_webview_window(HUD_LABEL) else {
        return Ok(());
    };
    window.destroy().map_err(|err| err.to_string())
}

/// 托盘菜单里那颗「桌面额度挂件」勾选项。勾选态只由前端回写：真正的开关是
/// `codex_hud_enabled` 与模块状态，所以不能拿窗口可见性当副本。
#[derive(Clone)]
pub struct HudTrayItem(pub tauri::menu::CheckMenuItem<tauri::Wry>);

#[tauri::command]
pub fn desko_hud_set_tray(app: AppHandle, checked: bool) -> Result<(), String> {
    let Some(item) = app.try_state::<HudTrayItem>() else {
        return Ok(());
    };
    item.0.set_checked(checked).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn desko_hud_open_codex(
    app: AppHandle,
    settings: Option<bool>,
    source: Option<String>,
) -> Result<(), String> {
    let Some(window) = app.get_webview_window(MAIN_LABEL) else {
        return Err("主窗口不可用".into());
    };
    window.show().map_err(|err| err.to_string())?;
    window.unminimize().map_err(|err| err.to_string())?;
    window.set_focus().map_err(|err| err.to_string())?;
    let event = if settings.unwrap_or(false) {
        "codex-hud:open-settings"
    } else {
        "codex-hud:open"
    };
    let source = source.filter(|name| matches!(name.as_str(), "codex" | "antigravity"));
    app.emit_to(MAIN_LABEL, event, source)
        .map_err(|err| err.to_string())
}

#[derive(Serialize)]
pub struct HudExpansionOffset {
    x: f64,
    y: f64,
}

#[cfg(windows)]
impl HudExpansionOffset {
    fn from_physical((x, y): (i32, i32), scale: f64) -> Self {
        Self { x: f64::from(x) / scale, y: f64::from(y) / scale }
    }
}

#[cfg(windows)]
fn fixed_hud_expanded<R: Runtime>(
    window: &WebviewWindow<R>,
    expanded: Option<bool>,
    preview: bool,
) -> Result<HudExpansionOffset, String> {
    let scale = window.scale_factor().map_err(|err| err.to_string())?;
    let state = window.state::<HudPlacement>();
    let (offset, expanded, changed) = {
        let placement = state.0.lock().map_err(|err| err.to_string())?;
        let expanded = expanded.unwrap_or(placement.expanded);
        let changed = placement.expanded != expanded || placement.region_scale != Some(scale);
        (placement.compact_offset, expanded, changed)
    };
    if !preview && changed {
        set_hud_region(window, (!expanded).then_some(offset), scale)?;
        let mut placement = state.0.lock().map_err(|err| err.to_string())?;
        placement.expanded = expanded;
        placement.region_scale = Some(scale);
    }
    Ok(HudExpansionOffset::from_physical(offset, scale))
}

#[tauri::command]
pub fn desko_hud_set_expanded(
    app: AppHandle,
    expanded: bool,
    preview: Option<bool>,
) -> Result<Option<HudExpansionOffset>, String> {
    let Some(window) = app.get_webview_window(HUD_LABEL) else {
        return Ok(None);
    };
    #[cfg(windows)]
    return fixed_hud_expanded(&window, Some(expanded), preview.unwrap_or(false)).map(Some);
    #[cfg(not(windows))]
    resize_hud_window(&window, expanded, preview.unwrap_or(false))
}

#[cfg(not(windows))]
fn resize_hud_window<R: Runtime>(
    window: &WebviewWindow<R>,
    expanded: bool,
    preview: bool,
) -> Result<Option<HudExpansionOffset>, String> {
    let size = if expanded {
        tauri::LogicalSize::new(HUD_EXPANDED_WIDTH, HUD_EXPANDED_HEIGHT)
    } else {
        tauri::LogicalSize::new(HUD_WIDTH, HUD_HEIGHT)
    };
    let position = window.outer_position().map_err(|err| err.to_string())?;
    let monitor = window.current_monitor().map_err(|err| err.to_string())?;
    let scale = window.scale_factor().map_err(|err| err.to_string())?;
    let state = window.state::<HudPlacement>();
    let (target, offset) = {
        let mut placement = state.0.lock().map_err(|err| err.to_string())?;
        let desired = placement.compact_origin.unwrap_or(position);
        let target = monitor.as_ref().map_or(desired, |monitor| {
            clamp_to_monitor(desired, monitor.work_area(), size.to_physical(scale))
        });
        // 将收起窗口的屏幕位置换算成展开窗口里的 CSS 像素。
        let offset = expanded.then(|| HudExpansionOffset {
            x: (f64::from(position.x) - f64::from(target.x)) / scale,
            y: (f64::from(position.y) - f64::from(target.y)) / scale,
        });
        if preview {
            return Ok(offset);
        }
        placement.compact_origin = (expanded && target != desired).then_some(desired);
        // 展开避让和收起归位的 Moved 事件不会触发拖动或覆盖保存位置。
        placement.position = Some(target);
        (target, offset)
    };
    window.set_size(size).map_err(|err| err.to_string())?;
    if target != position {
        window.set_position(target).map_err(|err| err.to_string())?;
    }
    Ok(offset)
}

#[tauri::command]
pub fn desko_hud_save_position(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    x: i32,
    y: i32,
) -> Result<Option<HudExpansionOffset>, String> {
    let Some(monitor) = app
        .monitor_from_point(f64::from(x), f64::from(y))
        .map_err(|err| err.to_string())?
    else {
        return Ok(None);
    };
    let raw = serde_json::to_string(&HudPosition { x, y })
        .map_err(|err| err.to_string())?;
    state.db.lock().map_err(|_| "读取挂件位置失败".to_string())?
        .set_meta(POSITION_KEY, &raw).map_err(|err| err.to_string())?;
    #[cfg(windows)]
    if let Some(window) = app.get_webview_window(HUD_LABEL) {
        let anchor = PhysicalPosition::new(x, y);
        let placement = window.state::<HudPlacement>();
        let reanchor = {
            let placement = placement.0.lock().map_err(|err| err.to_string())?;
            let (offset_x, offset_y) = placement.compact_offset;
            !placement.expanded && placement.position.is_some_and(|position| {
                anchor == PhysicalPosition::new(position.x + offset_x, position.y + offset_y)
            })
        };
        if reanchor {
            return place_fixed_hud(&window, anchor, monitor.work_area(), monitor.scale_factor()).map(Some);
        }
    }
    #[cfg(not(windows))]
    let _ = monitor;
    Ok(None)
}

/// 在光标处弹出挂件自己的右键菜单。
/// 必须是 async：`Menu::new`/`popup_menu` 内部要回主线程并等回执，同步命令会自锁。
#[tauri::command]
pub async fn desko_hud_context_menu(app: AppHandle) -> Result<(), String> {
    let Some(window) = app.get_webview_window(HUD_LABEL) else {
        return Err("挂件窗口不存在".into());
    };
    let always_on_top = hud_is_always_on_top(&window.as_ref().window())?;
    let top_label = if always_on_top { "取消置顶" } else { "始终置顶" };
    let toggle_top = MenuItem::with_id(&window, MENU_TOGGLE_TOP, top_label, true, None::<&str>)
        .map_err(|err| err.to_string())?;
    let settings = MenuItem::with_id(&window, MENU_SETTINGS, "挂件设置…", true, None::<&str>)
        .map_err(|err| err.to_string())?;
    let hide = MenuItem::with_id(&window, MENU_HIDE, "隐藏挂件", true, None::<&str>)
        .map_err(|err| err.to_string())?;
    let menu = Menu::with_items(&window, &[&toggle_top, &settings, &hide])
        .map_err(|err| err.to_string())?;
    window.popup_menu(&menu).map_err(|err| err.to_string())
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum HudLockedSource {
    Codex,
    Antigravity,
}

pub(super) fn authorize_locked_hud<R: Runtime>(
    app: &AppHandle<R>,
    state: &AppState,
    source: HudLockedSource,
) -> Result<(), String> {
    if app.get_webview_window(HUD_LABEL).is_none() {
        return Err("挂件窗口不存在".into());
    }
    let db = state
        .db
        .lock()
        .map_err(|_| "读取挂件设置失败".to_string())?;
    if db.get_meta("codex_hud_enabled").ok().flatten().as_deref() == Some("false") {
        return Err("桌面挂件已关闭".into());
    }
    let selected = db.get_meta("hud_source").map_err(|e| e.user_message())?;
    let codex = db
        .get_meta("codex_enabled")
        .map_err(|e| e.user_message())?
        .as_deref()
        == Some("true");
    let agy = db
        .get_meta("antigravity_enabled")
        .map_err(|e| e.user_message())?
        .as_deref()
        == Some("true");
    let allowed = match (selected.as_deref(), source) {
        (Some("both"), HudLockedSource::Codex) => codex,
        (Some("both"), HudLockedSource::Antigravity) => agy,
        (Some("antigravity"), HudLockedSource::Codex) => codex && !agy,
        (Some("antigravity"), HudLockedSource::Antigravity) => agy,
        (_, HudLockedSource::Codex) => codex,
        (_, HudLockedSource::Antigravity) => agy && !codex,
    };
    if !allowed {
        return Err("当前挂件未启用此来源".into());
    }
    Ok(())
}

/// 本地零点。部分时区零点跳时，从当天第一个有效分钟起算，和用量扫描的口径一致。
fn local_day_start(now: chrono::DateTime<Local>) -> Option<i64> {
    let midnight = now.date_naive().and_hms_opt(0, 0, 0)?;
    (0..1440)
        .find_map(|minute| {
            Local
                .from_local_datetime(&(midnight + Duration::minutes(minute)))
                .earliest()
        })
        .map(|value| value.timestamp())
}

fn locked_today(report: codex_session_manager::CodexSessionUsageReport) -> HudLockedToday {
    HudLockedToday {
        tokens: report.totals.total_tokens,
        cost_usd: report.totals.estimated_cost_usd,
    }
}

/// 只留挂件渲染要用的字段（含账号展示名，不含 token、API Key 等凭据）。
fn sanitize_locked_account(account: &CodexAccount) -> HudLockedAccount {
    let account_label = account
        .account_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            let email = account.email.trim();
            (!email.is_empty()).then(|| email.to_owned())
        });
    HudLockedAccount {
        account_label,
        auth_mode: account.auth_mode.clone(),
        authorization_status: account.authorization_status.clone(),
        quota: account.quota.clone(),
        quota_error: account.quota_error.clone(),
        usage_updated_at: account.usage_updated_at,
    }
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudLockedPayload {
    account: Option<HudLockedAccount>,
    agy_quota: Option<HudLockedAgyQuota>,
    today: Option<HudLockedToday>,
    quota_failed: bool,
    usage_failed: bool,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct HudLockedAgyQuota {
    hourly: Option<f64>,
    weekly: Option<f64>,
    model: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    account_label: Option<String>,
    is_wsl: bool,
}

#[derive(Debug, Serialize)]
pub struct HudLockedAccount {
    #[serde(skip_serializing_if = "Option::is_none")]
    account_label: Option<String>,
    auth_mode: CodexAuthMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    authorization_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    quota: Option<CodexQuota>,
    #[serde(skip_serializing_if = "Option::is_none")]
    quota_error: Option<CodexQuotaErrorInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage_updated_at: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudLockedToday {
    tokens: u64,
    cost_usd: Option<f64>,
}

fn query_locked_codex_usage() -> Result<HudLockedToday, String> {
    let now = Local::now();
    let day_start = local_day_start(now).unwrap_or_else(|| now.timestamp().saturating_sub(86_400));
    let day_end = now.timestamp().saturating_add(1);
    codex_session_manager::query_session_usage(Some(day_start), Some(day_end)).map(locked_today)
}

async fn refresh_locked_codex_quota() -> Result<Option<HudLockedAccount>, String> {
    let Some(account) = codex_account::get_current_account() else {
        return Ok(None);
    };
    let result = codex_quota::refresh_quotas_for_account_ids_in_background(
        std::slice::from_ref(&account.id),
        true,
    )
    .await?;
    let Some((_, quota)) = result.into_iter().next() else {
        return Ok(None);
    };
    let mut reading = sanitize_locked_account(&account);
    reading.quota = Some(quota?);
    reading.quota_error = None;
    reading.usage_updated_at = Some(Local::now().timestamp());
    Ok(Some(reading))
}

fn query_locked_agy_usage() -> Result<HudLockedToday, String> {
    let report = agy::history::today_usage()?;
    if report["discoveryFailed"] == true
        || report["failedSources"]
            .as_array()
            .is_some_and(|sources| !sources.is_empty())
    {
        return Err("AGY 今日用量读取不完整".into());
    }
    let sources = report["sources"]
        .as_object()
        .ok_or("AGY 今日用量格式无效")?;
    let tokens = sources
        .values()
        .filter_map(|value| value.as_u64())
        .fold(0_u64, u64::saturating_add);
    Ok(HudLockedToday {
        tokens,
        cost_usd: None,
    })
}

fn is_gemini_quota(group_name: Option<&str>, bucket: &serde_json::Value) -> bool {
    [
        group_name,
        bucket["id"].as_str(),
        bucket["name"].as_str(),
    ]
    .into_iter()
    .flatten()
    .any(|text| text.to_ascii_lowercase().contains("gemini"))
}

fn agy_quota_reading(quota: &serde_json::Value) -> HudLockedAgyQuota {
    let mut all_windows = HudLockedAgyQuota::default();
    let mut gemini_windows = HudLockedAgyQuota::default();
    let mut all_model: Option<f64> = None;
    let mut gemini_model: Option<f64> = None;

    for group in quota["groups"].as_array().into_iter().flatten() {
        let group_name = group["name"].as_str();
        for bucket in group["buckets"].as_array().into_iter().flatten() {
            let Some(value) = bucket["remaining"]
                .as_f64()
                .filter(|value| (0.0..=1.0).contains(value))
            else {
                continue;
            };
            let is_gemini = is_gemini_quota(group_name, bucket);
            match bucket["window"].as_str() {
                Some("5h") => {
                    all_windows.hourly = Some(all_windows.hourly.map_or(value, |p| p.min(value)));
                    if is_gemini {
                        gemini_windows.hourly =
                            Some(gemini_windows.hourly.map_or(value, |p| p.min(value)));
                    }
                }
                Some("weekly") => {
                    all_windows.weekly = Some(all_windows.weekly.map_or(value, |p| p.min(value)));
                    if is_gemini {
                        gemini_windows.weekly =
                            Some(gemini_windows.weekly.map_or(value, |p| p.min(value)));
                    }
                }
                None | Some("") => {
                    all_model = Some(all_model.map_or(value, |p| p.min(value)));
                    if is_gemini {
                        gemini_model = Some(gemini_model.map_or(value, |p| p.min(value)));
                    }
                }
                _ => continue,
            }
        }
    }

    let has_gemini_window = gemini_windows.hourly.is_some() || gemini_windows.weekly.is_some();
    HudLockedAgyQuota {
        hourly: if has_gemini_window {
            gemini_windows.hourly
        } else {
            all_windows.hourly
        },
        weekly: if has_gemini_window {
            gemini_windows.weekly
        } else {
            all_windows.weekly
        },
        model: gemini_model.or(all_model),
        ..HudLockedAgyQuota::default()
    }
}

type AgyTarget = agy::runtime::Target;

fn signed_in_agy(
    preferred_distro: Option<&str>,
) -> Result<Option<(AgyTarget, serde_json::Value)>, String> {
    let credential = |target: &AgyTarget| {
        target
            .status_for_display(true)
            .map(|mut status| status["credential"].take())
    };
    if let Some(distro) = preferred_distro {
        let target = if distro.is_empty() {
            AgyTarget::Windows
        } else {
            if !agy::runtime::running_targets()?
                .iter()
                .any(|running| running == distro)
            {
                return Err("当前 AGY 所在的 WSL 发行版未运行".into());
            }
            AgyTarget::Wsl {
                distro: distro.to_owned(),
            }
        };
        let value = credential(&target)?;
        return Ok((!value.is_null()).then_some((target, value)));
    }
    let target = AgyTarget::Windows;
    let mut failure = match credential(&target) {
        Ok(value) if !value.is_null() => return Ok(Some((target, value))),
        Ok(_) => None,
        Err(error) => Some(error),
    };
    for distro in agy::runtime::running_targets()? {
        let target = AgyTarget::Wsl { distro };
        match credential(&target) {
            Ok(value) if !value.is_null() => return Ok(Some((target, value))),
            Ok(_) => {}
            Err(error) => failure = Some(error),
        }
    }
    failure.map_or(Ok(None), Err)
}

/// 查询已经登录的 AGY CLI。Desko 账号库和 CLI 的当前登录均保持原样。
async fn refresh_locked_agy_quota(
    preferred_distro: Option<String>,
) -> Result<Option<HudLockedAgyQuota>, String> {
    use sha2::{Digest, Sha256};
    let active =
        tauri::async_runtime::spawn_blocking(move || signed_in_agy(preferred_distro.as_deref()))
            .await
            .map_err(|_| "AGY 刷新中断")??;
    let Some((target, credential)) = active else {
        return Ok(None);
    };
    let is_wsl = matches!(target, AgyTarget::Wsl { .. });
    let mut credential = agy::oauth::identify(credential).await?;
    let email = agy::email(&credential).ok_or("无法确认 AGY 登录")?;
    credential["id_token_email"] = serde_json::json!(email);
    let digest = Sha256::digest(email.to_ascii_lowercase().as_bytes());
    let id = uuid::Uuid::from_slice(&digest[..16])
        .map_err(|_| "无法初始化 AGY 额度查询")?
        .to_string();
    let query_email = email.clone();
    let query_credential = credential.clone();
    let quota = tauri::async_runtime::spawn_blocking(move || {
        let result = target.quota_for_credential(&id, &query_email, &query_credential)?;
        agy::quota(&result["usage"])
    })
    .await
    .map_err(|_| "AGY 刷新中断")?;
    let quota = match quota {
        Ok(quota) => quota,
        Err(_) => agy::legacy_quota::refresh(&email, &credential).await?.0,
    };
    let mut reading = agy_quota_reading(&quota);
    reading.account_label = Some(email);
    reading.is_wsl = is_wsl;
    Ok(Some(reading))
}

/// 本地用量和联网额度分开读取，网络请求不会阻塞用量刷新。
#[tauri::command]
pub async fn desko_hud_refresh_locked(
    window: WebviewWindow,
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    source: HudLockedSource,
    refresh_quota: bool,
    agy_distro: Option<String>,
) -> Result<HudLockedPayload, String> {
    if window.label() != MAIN_LABEL {
        return Err("请由主窗口刷新挂件".into());
    }
    authorize_locked_hud(&app, state.inner(), source)?;
    let mut payload = HudLockedPayload::default();
    if refresh_quota {
        match source {
            HudLockedSource::Codex => match refresh_locked_codex_quota().await {
                Ok(account) => payload.account = account,
                Err(_) => payload.quota_failed = true,
            },
            HudLockedSource::Antigravity => match refresh_locked_agy_quota(agy_distro).await {
                Ok(quota) => payload.agy_quota = quota,
                Err(_) => payload.quota_failed = true,
            },
        }
    } else {
        let usage = tauri::async_runtime::spawn_blocking(move || match source {
            HudLockedSource::Codex => query_locked_codex_usage(),
            HudLockedSource::Antigravity => query_locked_agy_usage(),
        })
        .await;
        match usage {
            Ok(Ok(today)) => payload.today = Some(today),
            _ => payload.usage_failed = true,
        }
    }
    authorize_locked_hud(&app, state.inner(), source)?;
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_hud_reaches_work_area_edge_on_scaled_monitor() {
        let work_area = tauri::PhysicalRect {
            position: PhysicalPosition::new(-1920, 0),
            size: PhysicalSize::new(1920, 1040),
        };
        let edge = PhysicalPosition::new(0, 1040);
        let compact = compact_size(1.5);
        let expanded = tauri::LogicalSize::new(HUD_EXPANDED_WIDTH, HUD_EXPANDED_HEIGHT)
            .to_physical(1.5);

        let compact_position = clamp_to_monitor(edge, &work_area, compact);
        assert_eq!(compact_position, PhysicalPosition::new(-234, 935));
        let expanded_position = PhysicalPosition::new(
            edge.x - expanded.width as i32,
            edge.y - expanded.height as i32,
        );
        assert_eq!(clamp_to_monitor(compact_position, &work_area, expanded), expanded_position);
        #[cfg(windows)]
        {
            let (surface, offset) = fixed_hud_geometry(compact_position, &work_area, 1.5);
            assert_eq!(surface, expanded_position);
            assert_eq!(offset.0 + compact.width as i32, expanded.width as i32);
            assert_eq!(offset.1 + compact.height as i32, expanded.height as i32);
        }
    }

    #[test]
    fn locked_payload_only_exposes_render_fields() {
        let payload = HudLockedPayload {
            account: Some(HudLockedAccount {
                account_label: Some("demo@example.com".into()),
                auth_mode: CodexAuthMode::OAuth,
                authorization_status: Some("ok".into()),
                quota: None,
                quota_error: None,
                usage_updated_at: Some(1_700_000_000),
            }),
            today: Some(HudLockedToday {
                tokens: 1234,
                cost_usd: Some(0.25),
            }),
            ..HudLockedPayload::default()
        };
        let json = serde_json::to_value(payload).expect("serialize hud payload");
        let account = json["account"].as_object().expect("account object");
        for key in account.keys() {
            assert!(
                matches!(
                    key.as_str(),
                    "account_label"
                        | "auth_mode"
                        | "authorization_status"
                        | "quota"
                        | "quota_error"
                        | "usage_updated_at"
                ),
                "unexpected account field: {key}"
            );
        }
        assert!(!account.contains_key("id"));
        assert!(!account.contains_key("email"));
        assert!(!account.contains_key("tokens"));
        assert!(!account.contains_key("openai_api_key"));
        assert_eq!(account["auth_mode"], "oauth");
        assert_eq!(json["today"]["tokens"], 1234);
        assert_eq!(json["today"]["costUsd"], 0.25);
    }

    #[test]
    fn locked_agy_payload_only_exposes_current_remaining_fractions() {
        let quota = serde_json::json!({
            "groups": [{
                "name": "Example",
                "buckets": [
                    {"window": "5h", "remaining": 0.65, "name": "First model"},
                    {"window": "5h", "remaining": 0.25, "name": "Second model"},
                    {"window": "weekly", "remaining": 0.7},
                    {"window": "weekly", "remaining": -0.1},
                    {"window": null, "remaining": 0.4}
                ]
            }],
            "credential": {"email": "private@example.test"}
        });
        let payload = HudLockedPayload {
            agy_quota: Some(agy_quota_reading(&quota)),
            ..HudLockedPayload::default()
        };
        let json = serde_json::to_value(payload).expect("serialize HUD readings");
        assert_eq!(json["agyQuota"], serde_json::json!({"hourly": 0.25, "weekly": 0.7, "model": 0.4, "isWsl": false}));
    }

    #[test]
    fn locked_agy_quota_prefers_gemini_over_third_party_models() {
        let quota = serde_json::json!({
            "groups": [
                {
                    "name": "Claude and GPT models",
                    "buckets": [
                        {"id": "claude-5h", "window": "5h", "remaining": 0.05},
                        {"id": "claude-weekly", "window": "weekly", "remaining": 0.0}
                    ]
                },
                {
                    "name": "Gemini Models",
                    "buckets": [
                        {"id": "gemini-5h", "window": "5h", "remaining": 0.85},
                        {"id": "gemini-weekly", "window": "weekly", "remaining": 0.92}
                    ]
                }
            ]
        });
        let reading = agy_quota_reading(&quota);
        assert_eq!(reading.hourly, Some(0.85));
        assert_eq!(reading.weekly, Some(0.92));
    }

    #[test]
    fn local_day_start_is_today_midnight() {
        let now = Local
            .with_ymd_and_hms(2026, 10, 26, 15, 30, 0)
            .single()
            .expect("local datetime");
        let start = local_day_start(now).expect("day start");
        assert!(start <= now.timestamp());
        assert!(now.timestamp() - start < 24 * 60 * 60 + 1);
    }
}
