#![windows_subsystem = "windows"]

use std::fs;
use std::mem::{size_of, zeroed};

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetDisplayConfigBufferSizes, GetMonitorBrightness,
    GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR, QueryDisplayConfig,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, PHYSICAL_MONITOR, QDC_ALL_PATHS,
};
use windows::Win32::Foundation::{
    ERROR_SUCCESS, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetSysColorBrush, UpdateWindow, COLOR_WINDOW, HDC, HMONITOR,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NOTIFYICONDATAW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, LoadCursorW, LoadIconW,
    PostQuitMessage, RegisterClassExW, ShowWindow, TranslateMessage, CS_HREDRAW,
    CS_VREDRAW, CW_USEDEFAULT, HICON, IDC_ARROW, IDI_APPLICATION, MSG, SW_SHOW, WINDOW_EX_STYLE,
    WNDCLASSEXW, WM_APP, WM_DESTROY, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

const TRAY_ID: u32 = 1;
const WM_TRAY: u32 = WM_APP + 1;

struct NativeState {
    ddc_lines: Vec<String>,
}

unsafe extern "system" fn monitor_enum(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let state = &mut *(lparam.0 as *mut NativeState);
    let mut count = 0u32;
    if let Err(e) = GetNumberOfPhysicalMonitorsFromHMONITOR(hmonitor, &mut count) {
        state.ddc_lines.push(format!("ddc count error: {e}"));
        return BOOL(1);
    }
    if count == 0 {
        return BOOL(1);
    }
    let mut monitors: Vec<PHYSICAL_MONITOR> = (0..count).map(|_| zeroed()).collect();
    if let Err(e) = GetPhysicalMonitorsFromHMONITOR(hmonitor, &mut monitors) {
        state.ddc_lines.push(format!("ddc enumerate error: {e}"));
        return BOOL(1);
    }
    for (i, mon) in monitors.iter().enumerate() {
        let mut min = 0u32;
        let mut cur = 0u32;
        let mut max = 0u32;
        let rc = GetMonitorBrightness(mon.hPhysicalMonitor, &mut min, &mut cur, &mut max);
        state.ddc_lines.push(format!(
            "ddc[{i}] rc={rc} min={min} cur={cur} max={max}"
        ));
    }
    let _ = DestroyPhysicalMonitors(&monitors);
    BOOL(1)
}

fn probe_ddc() -> Vec<String> {
    let mut state = NativeState {
        ddc_lines: Vec::new(),
    };
    unsafe {
        let lparam = LPARAM((&mut state as *mut NativeState) as isize);
        let ok = EnumDisplayMonitors(None, None, Some(monitor_enum), lparam);
        if !ok.as_bool() {
            state.ddc_lines.push("ddc EnumDisplayMonitors failed".to_string());
        }
    }
    state.ddc_lines
}

fn probe_ccd() -> String {
    unsafe {
        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        let err = GetDisplayConfigBufferSizes(QDC_ALL_PATHS, &mut path_count, &mut mode_count);
        if err != ERROR_SUCCESS {
            return format!("ccd buffer sizes failed: {err:?}");
        }
        let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> =
            (0..path_count).map(|_| zeroed()).collect();
        let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> =
            (0..mode_count).map(|_| zeroed()).collect();
        let err = QueryDisplayConfig(
            QDC_ALL_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        );
        format!("ccd query err={err:?} paths={path_count} modes={mode_count}")
    }
}

fn probe_config() -> String {
    let path = std::env::args().nth(1).unwrap_or_else(|| "config.json".to_string());
    match fs::read_to_string(&path) {
        Ok(text) => {
            let has_version = text.contains("\"version\"");
            format!(
                "config path={path} bytes={} has_version={has_version}",
                text.len()
            )
        }
        Err(e) => format!("config path={path} read_error={e}"),
    }
}

fn tray_data(hwnd: HWND, icon: HICON) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ID;
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = icon;
    let mut tip: Vec<u16> = "MonitorBrightness Rust Spike".encode_utf16().collect();
    let len = tip.len().min(nid.szTip.len() - 1);
    for (i, code) in tip.drain(..len).enumerate() {
        nid.szTip[i] = code;
    }
    nid
}

unsafe fn remove_tray(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ID;
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_DESTROY => {
            remove_tray(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn run() -> Result<(), String> {
    unsafe {
        let module: HMODULE = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let instance = HINSTANCE(module.0);
        let class_name = w!("MonitorBrightnessRustSpike");
        let icon: HICON = LoadIconW(None, IDI_APPLICATION).map_err(|e| e.to_string())?;
        let cursor = LoadCursorW(None, IDC_ARROW).map_err(|e| e.to_string())?;
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: icon,
            hCursor: cursor,
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: class_name,
            hIconSm: icon,
        };
        if RegisterClassExW(&wc) == 0 {
            return Err("RegisterClassExW failed".to_string());
        }
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("MonitorBrightness Rust Spike"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            420,
            180,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(|e| e.to_string())?;
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        let nid = tray_data(hwnd, icon);
        let tray_ok = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        let report = format!(
            "config: {}\ntray={tray_ok}\n{}\n{}\n",
            probe_config(),
            probe_ddc().join("\n"),
            probe_ccd()
        );
        fs::write("spike-report.txt", report).map_err(|e| e.to_string())?;

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        let _ = fs::write("spike-error.txt", e);
    }
}
