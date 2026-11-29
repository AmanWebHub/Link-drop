use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::mem::{size_of, zeroed};
use std::net::{TcpListener, TcpStream};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

const DOWNLOAD_BUFFER_BYTES: usize = 64 * 1024;
const WM_CREATE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_COMMAND: u32 = 0x0111;
const WM_TIMER: u32 = 0x0113;
const WM_CONTEXTMENU: u32 = 0x007B;
const WM_NULL: u32 = 0x0000;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_RBUTTONUP: u32 = 0x0205;
const DOWNLOAD_TIMER_ID: usize = 1;
const SERVER_POLL_TIMER_ID: usize = 2;
const URL_CONTROL_ID: usize = 101;
const FOLDER_CONTROL_ID: usize = 102;
const BROWSE_CONTROL_ID: usize = 103;
const EN_CHANGE: usize = 0x0300;
const BIF_RETURNONLYFSDIRS: u32 = 0x0001;
const BIF_NEWDIALOGSTYLE: u32 = 0x0040;
const COINIT_APARTMENTTHREADED: u32 = 0x2;
const RPC_E_CHANGED_MODE: i32 = 0x80010106u32 as i32;
const WM_CTLCOLOREDIT: u32 = 0x0133;
const WM_CTLCOLORSTATIC: u32 = 0x0138;
const WM_SETFONT: u32 = 0x0030;
const GWLP_USERDATA: i32 = -21;
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF0000;
const WS_CHILD: u32 = 0x40000000;
const WS_VISIBLE: u32 = 0x10000000;
const WS_TABSTOP: u32 = 0x00010000;
const WS_EX_CLIENTEDGE: u32 = 0x00000200;
const ES_AUTOHSCROLL: u32 = 0x0080;
const BS_PUSHBUTTON: u32 = 0;
const SW_HIDE: i32 = 0;
const SW_SHOW: i32 = 5;
const SW_SHOWNOACTIVATE: i32 = 4;
const SW_RESTORE: i32 = 9;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const PBM_SETRANGE32: u32 = 0x0406;
const PBM_SETPOS: u32 = 0x0402;
const INTERNET_OPEN_TYPE_PRECONFIG: u32 = 0;
const INTERNET_FLAG_RELOAD: u32 = 0x80000000;
const INTERNET_FLAG_NO_CACHE_WRITE: u32 = 0x04000000;
const INTERNET_FLAG_NO_UI: u32 = 0x02000000;
const HTTP_QUERY_CONTENT_TYPE: u32 = 1;
const HTTP_QUERY_CONTENT_LENGTH: u32 = 5;
const HTTP_QUERY_STATUS_CODE: u32 = 19;
const HTTP_QUERY_CONTENT_DISPOSITION: u32 = 47;
const HTTP_QUERY_FLAG_NUMBER: u32 = 0x20000000;
const ES_READONLY: u32 = 0x0800;

// --- Local bridge server ---------------------------------------------------
const BRIDGE_ADDR: &str = "127.0.0.1:47654";
const BRIDGE_MAX_HEADER_BYTES: usize = 8 * 1024;
const BRIDGE_MAX_BODY_BYTES: usize = 4 * 1024;
const BRIDGE_MAX_URL_LEN: usize = 4096;
const BRIDGE_READ_TIMEOUT: Duration = Duration::from_secs(5);
const BRIDGE_WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const BRIDGE_GUI_TIMEOUT: Duration = Duration::from_secs(3);

// --- System tray -----------------------------------------------------------
const TRAY_ICON_ID: u32 = 1;
const NIM_ADD: u32 = 0x00000000;
const NIM_DELETE: u32 = 0x00000002;
const NIF_MESSAGE: u32 = 0x00000001;
const NIF_ICON: u32 = 0x00000002;
const NIF_TIP: u32 = 0x00000004;
const MF_STRING: u32 = 0x0000;
const MF_SEPARATOR: u32 = 0x0800;
const TPM_RIGHTBUTTON: u32 = 0x0002;
const TPM_BOTTOMALIGN: u32 = 0x0020;
const IDI_APPLICATION: usize = 32512; // 0x7F00
const TRAY_MENU_OPEN: usize = 2001;
const TRAY_MENU_MINIMIZE: usize = 2002;
const TRAY_MENU_EXIT: usize = 2003;

// Registered window messages, resolved once at startup.
static WM_TRAYICON_MSG: AtomicU32 = AtomicU32::new(0);
static WM_TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const FOLDERID_DOWNLOADS: Guid = Guid {
    data1: 0x374DE290,
    data2: 0x123F,
    data3: 0x4565,
    data4: [0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7B],
};

#[allow(non_camel_case_types)]
type HWND = *mut c_void;
type HINSTANCE = *mut c_void;
type HICON = *mut c_void;
type HCURSOR = *mut c_void;
type HBRUSH = *mut c_void;
type HMENU = *mut c_void;
type HDC = *mut c_void;
type HBITMAP = *mut c_void;
type HFONT = *mut c_void;
type HGDIOBJ = *mut c_void;
type HINTERNET = *mut c_void;
type BOOL = i32;
type UINT = u32;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;

type WindowProcedure = unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT;

#[repr(C)]
struct WndClassExW {
    cb_size: u32,
    style: u32,
    wnd_proc: Option<WindowProcedure>,
    cls_extra: i32,
    wnd_extra: i32,
    instance: HINSTANCE,
    icon: HICON,
    cursor: HCURSOR,
    background: HBRUSH,
    menu_name: *const u16,
    class_name: *const u16,
    icon_small: HICON,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Msg {
    hwnd: HWND,
    message: u32,
    w_param: WPARAM,
    l_param: LPARAM,
    time: u32,
    point: Point,
}

#[repr(C)]
struct CreateStructW {
    create_params: *mut c_void,
    instance: HINSTANCE,
    menu: HMENU,
    parent: HWND,
    cy: i32,
    cx: i32,
    y: i32,
    x: i32,
    style: i32,
    name: *const u16,
    class: *const u16,
    ex_style: u32,
}

#[repr(C)]
struct BrowseInfoW {
    owner: HWND,
    root: *mut c_void,
    display_name: *mut u16,
    title: *const u16,
    flags: u32,
    callback: Option<unsafe extern "system" fn(HWND, u32, LPARAM, LPARAM) -> i32>,
    parameter: LPARAM,
    image: i32,
}

#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct PaintStruct {
    hdc: HDC,
    erase: BOOL,
    paint: Rect,
    restore: BOOL,
    inc_update: BOOL,
    reserved: [u8; 32],
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    image_size: u32,
    x_pixels_per_meter: i32,
    y_pixels_per_meter: i32,
    colors_used: u32,
    colors_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

// NOTIFYICONDATAW — full V4-sized structure. On x64 this is 976 bytes.
// Using the full size is accepted by all supported Windows versions.
#[repr(C)]
struct NotifyIconDataW {
    cb_size: u32,
    h_wnd: HWND,
    u_id: u32,
    u_flags: u32,
    u_callback_message: u32,
    h_icon: HICON,
    sz_tip: [u16; 128],
    dw_state: u32,
    dw_state_mask: u32,
    sz_info: [u16; 256],
    u_version: u32,
    sz_info_title: [u16; 64],
    dw_info_flags: u32,
    guid_item: Guid,
    h_balloon_icon: HICON,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(class: *const WndClassExW) -> u16;
    fn CreateWindowExW(
        ex_style: u32, class: *const u16, title: *const u16, style: u32,
        x: i32, y: i32, width: i32, height: i32,
        parent: HWND, menu: HMENU, instance: HINSTANCE, param: *mut c_void,
    ) -> HWND;
    fn DefWindowProcW(hwnd: HWND, message: UINT, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
    fn DestroyWindow(hwnd: HWND) -> BOOL;
    fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    fn LoadCursorW(instance: HINSTANCE, name: *const u16) -> HCURSOR;
    fn LoadIconW(instance: HINSTANCE, name: *const u16) -> HICON;
    fn ShowWindow(hwnd: HWND, command: i32) -> BOOL;
    fn UpdateWindow(hwnd: HWND) -> BOOL;
    fn IsIconic(hwnd: HWND) -> BOOL;
    fn SetForegroundWindow(hwnd: HWND) -> BOOL;
    fn PostMessageW(hwnd: HWND, message: UINT, w_param: WPARAM, l_param: LPARAM) -> BOOL;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn GetCursorPos(point: *mut Point) -> BOOL;
    fn CreatePopupMenu() -> HMENU;
    fn AppendMenuW(menu: HMENU, flags: UINT, item_id: usize, text: *const u16) -> BOOL;
    fn TrackPopupMenu(
        menu: HMENU, flags: UINT, x: i32, y: i32,
        reserved: i32, hwnd: HWND, rect: *const Rect,
    ) -> BOOL;
    fn DestroyMenu(menu: HMENU) -> BOOL;
    fn GetMessageW(msg: *mut Msg, hwnd: HWND, min: UINT, max: UINT) -> BOOL;
    fn TranslateMessage(msg: *const Msg) -> BOOL;
    fn DispatchMessageW(msg: *const Msg) -> LRESULT;
    fn PostQuitMessage(code: i32);
    fn SetTimer(
        hwnd: HWND, event_id: usize, elapse: u32,
        callback: Option<unsafe extern "system" fn(HWND, UINT, usize, u32)>,
    ) -> usize;
    fn KillTimer(hwnd: HWND, event_id: usize) -> BOOL;
    fn InvalidateRect(hwnd: HWND, rect: *const Rect, erase: BOOL) -> BOOL;
    fn SetWindowLongPtrW(hwnd: HWND, index: i32, value: isize) -> isize;
    fn GetWindowLongPtrW(hwnd: HWND, index: i32) -> isize;
    fn SetWindowTextW(hwnd: HWND, text: *const u16) -> BOOL;
    fn GetWindowTextLengthW(hwnd: HWND) -> i32;
    fn GetWindowTextW(hwnd: HWND, text: *mut u16, max: i32) -> i32;
    fn SendMessageW(hwnd: HWND, message: UINT, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
    fn BeginPaint(hwnd: HWND, paint: *mut PaintStruct) -> HDC;
    fn EndPaint(hwnd: HWND, paint: *const PaintStruct) -> BOOL;
    fn GetClientRect(hwnd: HWND, rect: *mut Rect) -> BOOL;
    fn GetWindowRect(hwnd: HWND, rect: *mut Rect) -> BOOL;
    fn CreateSolidBrush(color: u32) -> HBRUSH;
    fn DeleteObject(object: HGDIOBJ) -> BOOL;
    fn SetBkMode(dc: HDC, mode: i32) -> i32;
    fn SetBkColor(dc: HDC, color: u32) -> u32;
    fn SetTextColor(dc: HDC, color: u32) -> u32;
    fn FillRect(dc: HDC, rect: *const Rect, brush: HBRUSH) -> i32;
    fn CreateFontW(
        height: i32, width: i32, escapement: i32, orientation: i32,
        weight: i32, italic: u32, underline: u32, strike_out: u32,
        charset: u32, output_precision: u32, clip_precision: u32,
        quality: u32, pitch_and_family: u32, face: *const u16,
    ) -> HFONT;
    fn SelectObject(dc: HDC, object: HGDIOBJ) -> HGDIOBJ;
    fn CreateCompatibleDC(dc: HDC) -> HDC;
    fn DeleteDC(dc: HDC) -> BOOL;
    fn CreateDIBSection(
        dc: HDC, info: *const BitmapInfo, usage: u32,
        bits: *mut *mut c_void, section: *mut c_void, offset: u32,
    ) -> HBITMAP;
    fn PrintWindow(hwnd: HWND, dc: HDC, flags: u32) -> BOOL;
    fn SetWindowPos(
        hwnd: HWND, insert_after: HWND, x: i32, y: i32,
        width: i32, height: i32, flags: u32,
    ) -> BOOL;
    fn EnableWindow(hwnd: HWND, enable: BOOL) -> BOOL;
    fn Sleep(milliseconds: u32);
    fn GetDC(hwnd: HWND) -> HDC;
    fn ReleaseDC(hwnd: HWND, dc: HDC) -> i32;
    fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, kind: u32) -> i32;
}

#[link(name = "gdi32")]
extern "system" { fn GdiFlush() -> BOOL; }

#[link(name = "comctl32")]
extern "system" { fn InitCommonControls(); }

#[link(name = "shell32")]
extern "system" {
    fn SHGetKnownFolderPath(
        folder_id: *const Guid, flags: u32, token: *mut c_void, path: *mut *mut u16,
    ) -> i32;
    fn Shell_NotifyIconW(message: u32, data: *const NotifyIconDataW) -> BOOL;
}

#[link(name = "ole32")]
extern "system" {
    fn CoTaskMemFree(memory: *mut c_void);
    fn CoInitializeEx(reserved: *mut c_void, co_init: u32) -> i32;
    fn CoUninitialize();
}

#[link(name = "shell32")]
extern "system" {
    fn SHBrowseForFolderW(info: *mut BrowseInfoW) -> *mut c_void;
    fn SHGetPathFromIDListEx(item: *mut c_void, path: *mut u16, path_length: u32, flags: u32) -> BOOL;
}

#[link(name = "wininet")]
extern "system" {
    fn InternetOpenW(
        agent: *const u16, access_type: u32, proxy: *const u16,
        bypass: *const u16, flags: u32,
    ) -> HINTERNET;
    fn InternetOpenUrlW(
        session: HINTERNET, url: *const u16, headers: *const u16,
        headers_length: u32, flags: u32, context: usize,
    ) -> HINTERNET;
    fn InternetCloseHandle(handle: HINTERNET) -> BOOL;
    fn InternetReadFile(
        handle: HINTERNET, buffer: *mut c_void,
        bytes_to_read: u32, bytes_read: *mut u32,
    ) -> BOOL;
    fn HttpQueryInfoW(
        request: HINTERNET, info_level: u32, buffer: *mut c_void,
        buffer_length: *mut u32, index: *mut u32,
    ) -> BOOL;
}

// ----------------------------------------------------------------------------

enum DownloadEvent {
    Progress { percent: Option<usize>, text: String },
    Finished(Result<(u64, PathBuf), String>),
}

struct ServerRequest {
    url: String,
    response: mpsc::Sender<Result<(), String>>,
}

struct WindowState {
    url: HWND,
    folder: HWND,
    destination: HWND,
    browse: HWND,
    status: HWND,
    download: HWND,
    progress: HWND,
    normal_font: HFONT,
    heading_font: HFONT,
    download_folder: PathBuf,
    download_events: Option<Receiver<DownloadEvent>>,
    server_requests: Option<Receiver<ServerRequest>>,
    exiting: bool,
    tray_icon: HICON,
    tray_icon_added: bool,
}

impl WindowState {
    fn new() -> Self {
        Self {
            url: ptr::null_mut(),
            folder: ptr::null_mut(),
            destination: ptr::null_mut(),
            browse: ptr::null_mut(),
            status: ptr::null_mut(),
            download: ptr::null_mut(),
            progress: ptr::null_mut(),
            normal_font: ptr::null_mut(),
            heading_font: ptr::null_mut(),
            download_folder: download_folder(),
            download_events: None,
            server_requests: None,
            exiting: false,
            tray_icon: ptr::null_mut(),
            tray_icon_added: false,
        }
    }
}

static mut BACKGROUND_BRUSH: HBRUSH = ptr::null_mut();
static mut EDIT_BRUSH: HBRUSH = ptr::null_mut();

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn get_text(hwnd: HWND) -> String {
    unsafe {
        let length = GetWindowTextLengthW(hwnd).max(0) as usize;
        let mut buffer = vec![0u16; length + 1];
        let count = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32).max(0) as usize;
        String::from_utf16_lossy(&buffer[..count])
    }
}

unsafe fn set_text(hwnd: HWND, text: &str) {
    let value = wide(text);
    SetWindowTextW(hwnd, value.as_ptr());
    let mut rect: Rect = zeroed();
    if GetClientRect(hwnd, &mut rect) != 0 {
        InvalidateRect(hwnd, &rect, 1);
    }
    UpdateWindow(hwnd);
}

fn choose_download_folder(owner: HWND) -> Result<Option<PathBuf>, String> {
    unsafe {
        let init_result = CoInitializeEx(ptr::null_mut(), COINIT_APARTMENTTHREADED);
        if init_result < 0 && init_result != RPC_E_CHANGED_MODE {
            return Err(format!(
                "Could not initialize the folder picker (0x{:08X}).",
                init_result as u32
            ));
        }
        let uninitialize = init_result >= 0;
        let title = wide("Choose where downloaded files should be saved");
        let mut display_name = [0u16; 260];
        let mut info = BrowseInfoW {
            owner,
            root: ptr::null_mut(),
            display_name: display_name.as_mut_ptr(),
            title: title.as_ptr(),
            flags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
            callback: None,
            parameter: 0,
            image: 0,
        };
        let item = SHBrowseForFolderW(&mut info);
        let result = if item.is_null() {
            Ok(None)
        } else {
            let mut path = vec![0u16; 32_768];
            let found_path =
                SHGetPathFromIDListEx(item, path.as_mut_ptr(), path.len() as u32, 0) != 0;
            CoTaskMemFree(item);
            if !found_path {
                Err("Windows could not read the selected folder path.".to_owned())
            } else {
                let length = path
                    .iter()
                    .position(|character| *character == 0)
                    .unwrap_or(path.len());
                Ok(Some(PathBuf::from(std::ffi::OsString::from_wide(&path[..length]))))
            }
        };
        if uninitialize { CoUninitialize(); }
        result
    }
}

unsafe fn refresh_filename_preview(state: &mut WindowState) {
    if state.folder.is_null() || state.url.is_null() || state.destination.is_null() {
        return;
    }
    let entered_folder = get_text(state.folder);
    let entered_folder = entered_folder.trim();
    if !entered_folder.is_empty() {
        state.download_folder = PathBuf::from(entered_folder);
    }
    if entered_folder.is_empty() {
        set_text(state.destination, "Enter or choose a download folder");
        return;
    }
    let url = get_text(state.url).trim().to_owned();
    let folder = state.download_folder.clone();
    if url.is_empty() {
        set_text(state.destination, "Paste a link to preview its file name");
    } else {
        let preview = direct_file_preview_path(&url, &folder);
        set_text(state.destination, &preview.to_string_lossy());
    }
}

unsafe fn create_control(
    parent: HWND, class: &str, text: &str, style: u32, ex_style: u32,
    x: i32, y: i32, width: i32, height: i32, id: usize, instance: HINSTANCE,
) -> HWND {
    let class_name = wide(class);
    let text_value = wide(text);
    CreateWindowExW(
        ex_style, class_name.as_ptr(), text_value.as_ptr(), style,
        x, y, width, height, parent, id as HMENU, instance, ptr::null_mut(),
    )
}

unsafe fn apply_font(hwnd: HWND, font: HFONT) {
    SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1);
}

unsafe fn create_controls(hwnd: HWND, state: &mut WindowState, instance: HINSTANCE) {
    let normal_face = wide("Segoe UI");
    state.normal_font = CreateFontW(
        -18, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, normal_face.as_ptr(),
    );
    state.heading_font = CreateFontW(
        -31, 0, 0, 0, 650, 0, 0, 0, 1, 0, 0, 5, 0, normal_face.as_ptr(),
    );

    let label_style = WS_CHILD | WS_VISIBLE;
    let edit_style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL;

    let label = |text: &str, x, y, width, height| unsafe {
        create_control(hwnd, "STATIC", text, label_style, 0, x, y, width, height, 0, instance)
    };

    let badge = label("LINKDROP  /  DIRECT FILE DOWNLOAD", 58, 34, 400, 25);
    apply_font(badge, state.normal_font);
    let heading = label("Save a direct file link", 58, 74, 780, 48);
    apply_font(heading, state.heading_font);
    let intro = label(
        "Download a file from a direct HTTP or HTTPS URL to your computer.",
        60, 127, 790, 26,
    );
    apply_font(intro, state.normal_font);

    let url_label = label("FILE URL", 60, 192, 260, 24);
    apply_font(url_label, state.normal_font);

    state.url = create_control(
        hwnd, "EDIT", "", edit_style, WS_EX_CLIENTEDGE,
        60, 221, 820, 42, URL_CONTROL_ID, instance,
    );
    apply_font(state.url, state.normal_font);
    let url_hint = wide("https://example.com/file.zip");
    SendMessageW(state.url, 0x1501, 1, url_hint.as_ptr() as LPARAM);

    let path_label = label("DOWNLOAD FOLDER", 60, 290, 420, 24);
    apply_font(path_label, state.normal_font);
    let default_path = state.download_folder.to_string_lossy().into_owned();
    state.folder = create_control(
        hwnd, "EDIT", &default_path, edit_style, WS_EX_CLIENTEDGE,
        60, 319, 680, 42, FOLDER_CONTROL_ID, instance,
    );
    apply_font(state.folder, state.normal_font);

    state.browse = create_control(
        hwnd, "BUTTON", "Browse...",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON, 0,
        755, 319, 125, 42, BROWSE_CONTROL_ID, instance,
    );
    apply_font(state.browse, state.normal_font);

    let save_as_label = label("FILE PREVIEW", 60, 373, 420, 24);
    apply_font(save_as_label, state.normal_font);

    state.destination = create_control(
        hwnd, "EDIT", "Paste a link to preview its file name",
        edit_style | ES_READONLY, WS_EX_CLIENTEDGE, 60, 401, 820, 38, 0, instance,
    );
    apply_font(state.destination, state.normal_font);

    state.download = create_control(
        hwnd, "BUTTON", "Download file",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON, 0,
        60, 465, 190, 48, 100, instance,
    );
    apply_font(state.download, state.normal_font);

    state.progress = create_control(
        hwnd, "msctls_progress32", "", WS_CHILD | WS_VISIBLE,
        0, 60, 523, 820, 18, 0, instance,
    );
    SendMessageW(state.progress, PBM_SETRANGE32, 0, 100);

    state.status = create_control(
        hwnd, "STATIC", "Ready. Paste a direct file URL to begin.",
        WS_CHILD | WS_VISIBLE, 0, 60, 555, 820, 28, 0, instance,
    );
    apply_font(state.status, state.normal_font);

    let note = label(
        "Only direct HTTP/HTTPS file links are supported. Webpages, JSON responses, and playlists are rejected.",
        60, 600, 820, 28,
    );
    apply_font(note, state.normal_font);

    let footer = label("LinkDrop  ·  Your download stays on your device.", 60, 636, 820, 24);
    apply_font(footer, state.normal_font);
}

// ---- Download-start logic --------------------------------------------------

unsafe fn start_download(hwnd: HWND, state: &mut WindowState) -> Result<(), String> {
    if state.download_events.is_some() {
        return Err("DropLink is already downloading a file.".to_owned());
    }
    let url = get_text(state.url).trim().to_owned();
    let folder_text = get_text(state.folder);
    let folder_text = folder_text.trim();
    if folder_text.is_empty() {
        return Err("Choose or enter a download folder first.".to_owned());
    }
    let destination = PathBuf::from(folder_text);
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Enter a complete HTTP or HTTPS file URL.".to_owned());
    }

    EnableWindow(state.url, 0);
    EnableWindow(state.folder, 0);
    EnableWindow(state.browse, 0);
    EnableWindow(state.destination, 0);
    EnableWindow(state.download, 0);
    SendMessageW(state.progress, PBM_SETPOS, 0, 0);
    set_text(state.status, "Connecting to the file server...");

    let (sender, receiver) = mpsc::channel();
    state.download_events = Some(receiver);
    if SetTimer(hwnd, DOWNLOAD_TIMER_ID, 100, None) == 0 {
        state.download_events = None;
        EnableWindow(state.url, 1);
        EnableWindow(state.folder, 1);
        EnableWindow(state.browse, 1);
        EnableWindow(state.destination, 1);
        EnableWindow(state.download, 1);
        return Err("Could not start download progress updates.".to_owned());
    }

    thread::spawn(move || {
        let result = fs::create_dir_all(&destination)
            .map_err(|error| {
                format!(
                    "Could not create the download folder '{}': {error}",
                    destination.display()
                )
            })
            .and_then(|()| {
                let mut requested_destination = destination;
                download_direct_file(&url, &mut requested_destination, &sender)
            });
        let _ = sender.send(DownloadEvent::Finished(result));
    });

    Ok(())
}

unsafe fn handle_server_request(hwnd: HWND, state: &mut WindowState, request: ServerRequest) {
    // If the app was minimized to the tray, bring it back when the extension starts a download.
    restore_window(hwnd);
    if state.download_events.is_some() {
        let _ = request
            .response
            .send(Err("DropLink is already downloading a file.".to_owned()));
        return;
    }
    if state.url.is_null() {
        let _ = request
            .response
            .send(Err("DropLink window is not ready.".to_owned()));
        return;
    }
    set_text(state.url, &request.url);
    refresh_filename_preview(state);
    match start_download(hwnd, state) {
        Ok(()) => { let _ = request.response.send(Ok(())); }
        Err(error) => { let _ = request.response.send(Err(error)); }
    }
}

// ---- System tray helpers ---------------------------------------------------

unsafe fn add_tray_icon(hwnd: HWND, state: &mut WindowState) -> bool {
    if state.tray_icon_added {
        return true;
    }
    let mut nid: NotifyIconDataW = zeroed();
    nid.cb_size = size_of::<NotifyIconDataW>() as u32;
    nid.h_wnd = hwnd;
    nid.u_id = TRAY_ICON_ID;
    nid.u_flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.u_callback_message = WM_TRAYICON_MSG.load(Ordering::Relaxed);
    if state.tray_icon.is_null() {
        state.tray_icon = LoadIconW(ptr::null_mut(), IDI_APPLICATION as *const u16);
    }
    nid.h_icon = state.tray_icon;
    let tip = wide("DropLink");
    for i in 0..tip.len().min(127) {
        nid.sz_tip[i] = tip[i];
    }
    if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
        state.tray_icon_added = true;
        true
    } else {
        false
    }
}

unsafe fn remove_tray_icon(hwnd: HWND, state: &mut WindowState) {
    if !state.tray_icon_added {
        return;
    }
    let mut nid: NotifyIconDataW = zeroed();
    nid.cb_size = size_of::<NotifyIconDataW>() as u32;
    nid.h_wnd = hwnd;
    nid.u_id = TRAY_ICON_ID;
    Shell_NotifyIconW(NIM_DELETE, &nid);
    state.tray_icon_added = false;
}

unsafe fn restore_window(hwnd: HWND) {
    if IsIconic(hwnd) != 0 {
        ShowWindow(hwnd, SW_RESTORE);
    } else {
        ShowWindow(hwnd, SW_SHOW);
    }
    SetForegroundWindow(hwnd);
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let mut point: Point = zeroed();
    if GetCursorPos(&mut point) == 0 {
        return;
    }
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let open_label = wide("Open DropLink");
    let minimize_label = wide("Minimize to Tray");
    let exit_label = wide("Exit DropLink");

    AppendMenuW(menu, MF_STRING, TRAY_MENU_OPEN, open_label.as_ptr());
    AppendMenuW(menu, MF_STRING, TRAY_MENU_MINIMIZE, minimize_label.as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    AppendMenuW(menu, MF_STRING, TRAY_MENU_EXIT, exit_label.as_ptr());

    // Required by Microsoft docs so the menu dismisses on click-away.
    SetForegroundWindow(hwnd);
    TrackPopupMenu(
        menu,
        TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
        point.x,
        point.y,
        0,
        hwnd,
        ptr::null(),
    );
    DestroyMenu(menu);
    PostMessageW(hwnd, WM_NULL, 0, 0);
}

// ---- Window procedure ------------------------------------------------------

unsafe extern "system" fn window_proc(
    hwnd: HWND, message: UINT, w_param: WPARAM, l_param: LPARAM,
) -> LRESULT {
    if message == 0x0081 {
        let create = l_param as *const CreateStructW;
        if !create.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*create).create_params as isize);
        }
        return 1;
    }

    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;

    // Handle the dynamically registered messages first.
    let taskbar_created = WM_TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
    if taskbar_created != 0 && message == taskbar_created {
        // Windows Explorer restarted — the tray icon is gone, re-add it.
        if !state_ptr.is_null() {
            (*state_ptr).tray_icon_added = false;
            add_tray_icon(hwnd, &mut *state_ptr);
        }
        return 0;
    }

    let tray_msg = WM_TRAYICON_MSG.load(Ordering::Relaxed);
    if tray_msg != 0 && message == tray_msg {
        // V0 (default): LOWORD is the mouse/notification event.
        let event = (l_param as u32) & 0xFFFF;
        match event {
            WM_LBUTTONDBLCLK => { restore_window(hwnd); }
            WM_RBUTTONUP | WM_CONTEXTMENU => { show_tray_menu(hwnd); }
            _ => {}
        }
        return 0;
    }

    match message {
        WM_CREATE => {
            InitCommonControls();
            if !state_ptr.is_null() {
                let instance = GetModuleHandleW(ptr::null());
                create_controls(hwnd, &mut *state_ptr, instance);
                if (*state_ptr).server_requests.is_some() {
                    SetTimer(hwnd, SERVER_POLL_TIMER_ID, 100, None);
                }
                add_tray_icon(hwnd, &mut *state_ptr);
            }
            0
        }

        WM_CLOSE => {
            // X button hides to tray. The tray "Exit" item destroys the window.
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                if state.exiting {
                    DestroyWindow(hwnd);
                } else if state.tray_icon_added {
                    ShowWindow(hwnd, SW_HIDE);
                } else {
                    // No tray icon means we couldn't hide safely — close normally.
                    DestroyWindow(hwnd);
                }
            } else {
                DestroyWindow(hwnd);
            }
            0
        }

        WM_ERASEBKGND => 1,

        WM_PAINT => {
            let mut paint: PaintStruct = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            let mut rect: Rect = zeroed();
            GetClientRect(hwnd, &mut rect);
            FillRect(dc, &rect, BACKGROUND_BRUSH);
            let accent = CreateSolidBrush(0x00A7D6A4);
            let stripe = Rect { left: 60, top: 169, right: 880, bottom: 171 };
            FillRect(dc, &stripe, accent);
            DeleteObject(accent);
            EndPaint(hwnd, &paint);
            0
        }

        WM_CTLCOLORSTATIC => {
            let dc = w_param as HDC;
            SetTextColor(dc, 0x00E8EEF4);
            SetBkColor(dc, 0x0017202A);
            SetBkMode(dc, 2);
            BACKGROUND_BRUSH as LRESULT
        }

        WM_CTLCOLOREDIT => {
            let dc = w_param as HDC;
            SetTextColor(dc, 0x00F3F6FA);
            SetBkColor(dc, 0x00232F3D);
            EDIT_BRUSH as LRESULT
        }

        WM_COMMAND => {
            let control_id = w_param & 0xFFFF;
            let notification_code = (w_param >> 16) & 0xFFFF;

            // Tray menu commands
            match control_id {
                TRAY_MENU_OPEN => {
                    restore_window(hwnd);
                    return 0;
                }
                TRAY_MENU_MINIMIZE => {
                    ShowWindow(hwnd, SW_HIDE);
                    return 0;
                }
                TRAY_MENU_EXIT => {
                    if !state_ptr.is_null() {
                        (*state_ptr).exiting = true;
                    }
                    DestroyWindow(hwnd);
                    return 0;
                }
                _ => {}
            }

            if (control_id == URL_CONTROL_ID || control_id == FOLDER_CONTROL_ID)
                && notification_code == EN_CHANGE
                && !state_ptr.is_null()
            {
                refresh_filename_preview(&mut *state_ptr);
                return 0;
            }

            if control_id == BROWSE_CONTROL_ID && !state_ptr.is_null() {
                match choose_download_folder(hwnd) {
                    Ok(Some(folder)) => {
                        (*state_ptr).download_folder = folder.clone();
                        let folder_control = (*state_ptr).folder;
                        set_text(folder_control, &folder.to_string_lossy());
                    }
                    Ok(None) => {}
                    Err(error) => set_text((*state_ptr).status, &error),
                }
                return 0;
            }

            if control_id == 100 && !state_ptr.is_null() {
                let state = &mut *state_ptr;
                if let Err(error) = start_download(hwnd, state) {
                    set_text(state.status, &error);
                }
                return 0;
            }

            DefWindowProcW(hwnd, message, w_param, l_param)
        }

        WM_TIMER if w_param == SERVER_POLL_TIMER_ID && !state_ptr.is_null() => {
            let state = &mut *state_ptr;
            let requests: Vec<ServerRequest> = state
                .server_requests
                .as_ref()
                .map(|rx| rx.try_iter().collect())
                .unwrap_or_default();
            for request in requests {
                handle_server_request(hwnd, state, request);
            }
            0
        }

        WM_TIMER if w_param == DOWNLOAD_TIMER_ID && !state_ptr.is_null() => {
            let state = &mut *state_ptr;
            let events = state
                .download_events
                .as_ref()
                .map(|receiver| receiver.try_iter().collect::<Vec<_>>())
                .unwrap_or_default();

            for event in events {
                match event {
                    DownloadEvent::Progress { percent, text } => {
                        if let Some(percent) = percent {
                            SendMessageW(state.progress, PBM_SETPOS, percent, 0);
                        }
                        set_text(state.status, &text);
                    }
                    DownloadEvent::Finished(result) => {
                        KillTimer(hwnd, DOWNLOAD_TIMER_ID);
                        state.download_events = None;
                        EnableWindow(state.url, 1);
                        EnableWindow(state.folder, 1);
                        EnableWindow(state.browse, 1);
                        EnableWindow(state.destination, 1);
                        EnableWindow(state.download, 1);
                        match result {
                            Ok((bytes, saved_path)) => {
                                SendMessageW(state.progress, PBM_SETPOS, 100, 0);
                                set_text(state.destination, &saved_path.to_string_lossy());
                                set_text(
                                    state.status,
                                    &format!("Saved {bytes} bytes to {}", saved_path.display()),
                                );
                            }
                            Err(error) => {
                                SendMessageW(state.progress, PBM_SETPOS, 0, 0);
                                set_text(state.status, &error);
                            }
                        }
                    }
                }
            }
            0
        }

        WM_DESTROY => {
            if !state_ptr.is_null() {
                // Remove the tray icon before exiting so no orphaned icon remains.
                remove_tray_icon(hwnd, &mut *state_ptr);

                if !(*state_ptr).normal_font.is_null() {
                    DeleteObject((*state_ptr).normal_font);
                }
                if !(*state_ptr).heading_font.is_null() {
                    DeleteObject((*state_ptr).heading_font);
                }
            }
            PostQuitMessage(0);
            0
        }

        _ => DefWindowProcW(hwnd, message, w_param, l_param),
    }
}

// ---- Direct-download engine (unchanged) -----------------------------------

struct InternetHandle(HINTERNET);
impl Drop for InternetHandle {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                InternetCloseHandle(self.0);
            }
        }
    }
}

unsafe fn query_number(request: HINTERNET, header: u32) -> Option<u32> {
    let mut value = 0u32;
    let mut length = size_of::<u32>() as u32;
    if HttpQueryInfoW(
        request, header | HTTP_QUERY_FLAG_NUMBER,
        &mut value as *mut u32 as *mut c_void, &mut length, ptr::null_mut(),
    ) != 0
    { Some(value) } else { None }
}

unsafe fn query_header(request: HINTERNET, header: u32) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut length = (buffer.len() * size_of::<u16>()) as u32;
    if HttpQueryInfoW(
        request, header, buffer.as_mut_ptr() as *mut c_void,
        &mut length, ptr::null_mut(),
    ) != 0
    {
        let count = (length as usize / size_of::<u16>()).min(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..count]).trim_matches('\0').to_owned())
    } else { None }
}

fn download_folder() -> PathBuf {
    unsafe {
        let mut known_folder_path = ptr::null_mut();
        let result = SHGetKnownFolderPath(&FOLDERID_DOWNLOADS, 0, ptr::null_mut(), &mut known_folder_path);
        if result >= 0 && !known_folder_path.is_null() {
            let mut length = 0;
            while *known_folder_path.add(length) != 0 { length += 1; }
            let path = PathBuf::from(std::ffi::OsString::from_wide(
                std::slice::from_raw_parts(known_folder_path, length),
            ));
            CoTaskMemFree(known_folder_path as *mut c_void);
            if !path.as_os_str().is_empty() { return path; }
        }
        if !known_folder_path.is_null() { CoTaskMemFree(known_folder_path as *mut c_void); }
    }
    let root = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    root.join("Downloads")
}

fn mime_extension(content_type: &str) -> Option<&'static str> {
    let media_type = content_type.split(';').next().unwrap_or("").trim();
    match media_type {
        "video/mp4" | "application/mp4" => Some("mp4"),
        "video/webm" => Some("webm"),
        "video/quicktime" => Some("mov"),
        "video/x-matroska" => Some("mkv"),
        "video/x-msvideo" => Some("avi"),
        "video/x-flv" => Some("flv"),
        "video/mpeg" => Some("mpeg"),
        "video/3gpp" => Some("3gp"),
        "audio/mpeg" | "audio/mp3" => Some("mp3"),
        "audio/mp4" | "audio/x-m4a" => Some("m4a"),
        "audio/aac" => Some("aac"),
        "audio/ogg" | "application/ogg" => Some("ogg"),
        "audio/wav" | "audio/x-wav" => Some("wav"),
        "audio/flac" | "audio/x-flac" => Some("flac"),
        "audio/webm" => Some("webm"),
        "application/pdf" => Some("pdf"),
        "image/jpeg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/avif" => Some("avif"),
        "application/zip" => Some("zip"),
        _ => None,
    }
}

fn decode_percent_encoding(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                decoded.push(byte);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn response_filename(content_disposition: &str) -> Option<String> {
    let parameters: Vec<&str> = content_disposition.split(';').map(str::trim).collect();
    for parameter in &parameters {
        if let Some((key, value)) = parameter.split_once('=') {
            if key.trim().eq_ignore_ascii_case("filename*") {
                let encoded = value.trim().trim_matches('"');
                if let Some((_, data)) = encoded.split_once("''") {
                    return Some(decode_percent_encoding(data));
                }
            }
        }
    }
    parameters.iter().find_map(|parameter| {
        let (key, value) = parameter.split_once('=')?;
        if key.trim().eq_ignore_ascii_case("filename") {
            Some(value.trim().trim_matches('"').to_owned())
        } else { None }
    })
}

fn safe_file_component(value: &str) -> String {
    let name = value.rsplit(|c| c == '/' || c == char::from(92)).next().unwrap_or(value);
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control()
            && !matches!(*c as u32, 0x3C | 0x3E | 0x3A | 0x22 | 0x2F | 0x5C | 0x7C | 0x3F | 0x2A))
        .collect();
    let cleaned = cleaned.trim().trim_end_matches(|c| c == '.' || c == ' ');
    if cleaned.is_empty() { return "download".to_owned(); }
    let device_name = cleaned.split('.').next().unwrap_or(cleaned);
    if ["CON","PRN","AUX","NUL","COM1","COM2","COM3","COM4","COM5","COM6","COM7","COM8","COM9",
        "LPT1","LPT2","LPT3","LPT4","LPT5","LPT6","LPT7","LPT8","LPT9"]
        .iter().any(|r| device_name.eq_ignore_ascii_case(r))
    { format!("_{cleaned}") } else { cleaned.to_owned() }
}

fn file_stem_and_extension(filename: &str) -> (String, Option<String>) {
    match filename.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty()
                && (1..=8).contains(&extension.len())
                && extension.chars().all(|c| c.is_ascii_alphanumeric()) =>
        { (stem.to_owned(), Some(extension.to_ascii_lowercase())) }
        _ => (filename.to_owned(), None),
    }
}

fn choose_download_path(
    url: &str, requested: &PathBuf, content_type: &str, content_disposition: &str,
) -> Result<PathBuf, String> {
    let folder = if requested.as_os_str().is_empty() { download_folder() } else { requested.clone() };
    let from_header = response_filename(content_disposition);
    let from_url = url.split(['?', '#']).next().unwrap_or(url).rsplit('/').next()
        .filter(|p| !p.is_empty()).map(decode_percent_encoding);
    let url_candidate = from_url.unwrap_or_else(|| "download".to_owned());
    let (_, url_extension) = file_stem_and_extension(&safe_file_component(&url_candidate));
    let candidate = safe_file_component(&from_header.unwrap_or(url_candidate));
    let (stem, candidate_extension) = file_stem_and_extension(&candidate);
    let extension = mime_extension(content_type).map(str::to_owned)
        .or(candidate_extension).or(url_extension)
        .unwrap_or_else(|| "bin".to_owned());
    let stem = safe_file_component(&stem);
    for suffix in 1u32..=10_000 {
        let filename = if suffix == 1 { format!("{stem}.{extension}") }
                       else { format!("{stem} ({suffix}).{extension}") };
        let path = folder.join(filename);
        let mut part = path.as_os_str().to_os_string();
        part.push(".part");
        if !path.exists() && !PathBuf::from(part).exists() { return Ok(path); }
    }
    Err("Could not find an unused automatic filename in the download folder.".to_owned())
}

fn decode_basic_html_entities(value: &str) -> String {
    value.replace("&amp;", "&").replace("&#38;", "&")
        .replace("&quot;", "\"").replace("&#39;", "'")
        .replace("&lt;", "<").replace("&gt;", ">")
}

fn resolve_page_link(base: &str, link: &str) -> Option<String> {
    let link = decode_basic_html_entities(link.trim().trim_matches(['\'', '"']));
    if link.is_empty() || link.starts_with('#') || link.starts_with("javascript:")
        || link.starts_with("mailto:") || link.starts_with("data:") { return None; }
    if link.starts_with("https://") || link.starts_with("http://") { return Some(link); }
    let scheme_end = base.find("://")?;
    let authority_start = scheme_end + 3;
    let authority_end = base[authority_start..].find('/').map(|i| authority_start + i)
        .unwrap_or(base.len());
    let origin = &base[..authority_end];
    if link.starts_with("//") { return Some(format!("{}:{}", &base[..scheme_end], link)); }
    if link.starts_with('/') { return Some(format!("{origin}{link}")); }
    let path_end = base.find(['?', '#']).unwrap_or(base.len());
    let path = &base[..path_end];
    let directory_end = path.rfind('/').filter(|index| *index >= authority_end)
        .unwrap_or(authority_end);
    Some(format!("{}/{}", &base[..directory_end], link))
}

fn extract_download_link(page_url: &str, html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut candidates: Vec<(i32, String)> = Vec::new();
    let extensions = [".exe", ".msi", ".zip", ".7z", ".rar", ".pdf", ".dmg", ".iso", ".msix", ".cab", ".mp4", ".mp3", ".apk"];
    let mut offset = 0usize;
    while let Some(rel) = lower[offset..].find("<a") {
        let start = offset + rel;
        let Some(end_rel) = lower[start..].find('>') else { break; };
        let end = start + end_rel;
        let tag = &html[start..=end];
        let tag_lower = &lower[start..=end];
        if let Some(href_pos) = tag_lower.find("href") {
            let after = &tag[href_pos + 4..];
            if let Some(eq) = after.find('=') {
                let raw = after[eq + 1..].trim_start();
                let quote = raw.chars().next().unwrap_or(' ');
                let value = if quote == '\'' || quote == '"' {
                    raw[1..].find(quote).map(|n| &raw[1..1+n])
                } else { raw.split(|c: char| c.is_whitespace() || c == '>').next() };
                if let Some(value) = value {
                    if let Some(resolved) = resolve_page_link(page_url, value) {
                        let path = resolved.split(['?', '#']).next().unwrap_or(&resolved).to_ascii_lowercase();
                        let has_file_ext = extensions.iter().any(|ext| path.ends_with(ext));
                        let download_attr = tag_lower.contains("download");
                        let label = tag_lower.contains("download") || tag_lower.contains("installer")
                            || tag_lower.contains("here") || tag_lower.contains("click");
                        if has_file_ext || download_attr {
                            let score = if has_file_ext { 100 } else { 20 } + if label { 10 } else { 0 };
                            candidates.push((score, resolved));
                        }
                    }
                }
            }
        }
        offset = end + 1;
        if offset >= lower.len() { break; }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    if let Some((_, url)) = candidates.into_iter().next() { return Some(url); }
    // Handle common meta-refresh landing pages.
    if let Some(pos) = lower.find("url=") {
        let raw = html[pos + 4..].trim_start().trim_start_matches(['\'', '"']);
        let value = raw.split(['\'', '"', ';', '>']).next().unwrap_or("").trim();
        if let Some(url) = resolve_page_link(page_url, value) { return Some(url); }
    }
    None
}

fn download_direct_file(
    url: &str,
    requested_destination: &mut PathBuf,
    events: &Sender<DownloadEvent>,
) -> Result<(u64, PathBuf), String> {
    download_direct_file_inner(url, requested_destination, events, 0)
}

fn download_direct_file_inner(
    url: &str,
    requested_destination: &mut PathBuf,
    events: &Sender<DownloadEvent>,
    redirect_depth: usize,
) -> Result<(u64, PathBuf), String> {
    if !requested_destination.as_os_str().is_empty()
        && requested_destination.exists()
        && !requested_destination.is_dir()
    {
        return Err("The destination already exists; choose a different file name.".to_owned());
    }
    let mut temporary_path = None;
    // If this URL is an HTML landing page, the recursive call owns the actual
    // temporary file and final rename. Do not run this outer invocation's
    // temporary-file finalizer a second time.
    let mut delegated_download = false;
    let url_wide = wide(url);
    let agent = wide("LinkDrop/0.1");

    let request_result = (|| -> Result<(u64, PathBuf), String> {
        unsafe {
            let session = InternetOpenW(agent.as_ptr(), INTERNET_OPEN_TYPE_PRECONFIG,
                ptr::null(), ptr::null(), 0);
            if session.is_null() {
                return Err("Could not start the Windows network service.".to_owned());
            }
            let session = InternetHandle(session);
            let request = InternetOpenUrlW(
                session.0, url_wide.as_ptr(), ptr::null(), 0,
                INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_UI, 0,
            );
            if request.is_null() {
                return Err("Could not open this URL. Check the link and try again.".to_owned());
            }
            let request = InternetHandle(request);
            let status_code = query_number(request.0, HTTP_QUERY_STATUS_CODE).unwrap_or(0);
            if status_code != 200 && status_code != 206 {
                return Err(format!("The server returned HTTP status {status_code}."));
            }
            let content_type = query_header(request.0, HTTP_QUERY_CONTENT_TYPE)
                .unwrap_or_default().to_lowercase();
            let content_disposition = query_header(request.0, HTTP_QUERY_CONTENT_DISPOSITION)
                .unwrap_or_default();
            if content_type.starts_with("text/html") {
                if redirect_depth >= 3 {
                    return Err("This download page contains too many intermediate pages. Open the final file link directly.".to_owned());
                }
                let mut html_bytes = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    let mut count = 0u32;
                    if InternetReadFile(request.0, chunk.as_mut_ptr() as *mut c_void,
                        chunk.len() as u32, &mut count) == 0 {
                        return Err("Could not read the download page.".to_owned());
                    }
                    if count == 0 { break; }
                    if html_bytes.len().saturating_add(count as usize) > 2 * 1024 * 1024 {
                        return Err("The download page is too large to inspect safely. Open the final file link directly.".to_owned());
                    }
                    html_bytes.extend_from_slice(&chunk[..count as usize]);
                }
                let html = String::from_utf8_lossy(&html_bytes);
                let next_url = extract_download_link(url, &html).ok_or_else(||
                    "This page does not expose a recognizable direct file link. It may require browser JavaScript, cookies, or a manual click.".to_owned())?;
                drop(request);
                drop(session);
                delegated_download = true;
                return download_direct_file_inner(&next_url, requested_destination, events, redirect_depth + 1);
            }
            if content_type.starts_with("application/json")
                || content_type.starts_with("application/vnd.apple.mpegurl")
                || content_type.starts_with("application/x-mpegurl")
            {
                return Err(
                    "This link returned a webpage, JSON, or playlist instead of a file. Use a direct file URL."
                        .to_owned(),
                );
            }
            let selected_destination = choose_download_path(
                url, requested_destination, &content_type, &content_disposition,
            )?;
            let parent = selected_destination.parent()
                .filter(|path| !path.as_os_str().is_empty())
                .ok_or_else(|| "Could not determine the download folder.".to_owned())?;
            fs::create_dir_all(parent)
                .map_err(|error| format!("Could not create the save folder: {error}"))?;

            let mut part_name = selected_destination.as_os_str().to_os_string();
            part_name.push(".part");
            let part_path = PathBuf::from(part_name);
            temporary_path = Some(part_path.clone());
            let total = query_number(request.0, HTTP_QUERY_CONTENT_LENGTH).map(u64::from);

            let mut file = OpenOptions::new().write(true).create_new(true).open(&part_path)
                .map_err(|error| {
                    if error.kind() == std::io::ErrorKind::AlreadyExists {
                        "A temporary download file already exists. Remove it or choose another name."
                            .to_owned()
                    } else {
                        format!("Could not create the temporary download file: {error}")
                    }
                })?;

            let mut buffer = [0u8; DOWNLOAD_BUFFER_BYTES];
            let mut received = 0u64;
            loop {
                let mut count = 0u32;
                if InternetReadFile(request.0, buffer.as_mut_ptr() as *mut c_void,
                    buffer.len() as u32, &mut count) == 0
                {
                    return Err("The file transfer stopped because the network read failed.".to_owned());
                }
                if count == 0 { break; }
                file.write_all(&buffer[..count as usize])
                    .map_err(|error| format!("Could not write the downloaded file: {error}"))?;
                received += u64::from(count);
                let (percent, message) = if let Some(total) = total.filter(|s| *s > 0) {
                    let percent = (received.saturating_mul(100) / total).min(100) as usize;
                    (Some(percent), format!(
                        "Downloading... {percent}% ({:.1} / {:.1} MB)",
                        received as f64 / 1_048_576.0, total as f64 / 1_048_576.0))
                } else {
                    (None, format!("Downloading... {:.1} MB received", received as f64 / 1_048_576.0))
                };
                let _ = events.send(DownloadEvent::Progress { percent, text: message });
            }
            file.flush().map_err(|error| format!("Could not finish writing the file: {error}"))?;
            if received == 0 { return Err("The server returned an empty file.".to_owned()); }
            drop(file);
            Ok((received, selected_destination))
        }
    })();

    match request_result {
        Ok((bytes, saved_path)) if delegated_download => {
            // The recursive invocation has already completed the .part -> final
            // rename and updated requested_destination.
            Ok((bytes, saved_path))
        }
        Ok((bytes, saved_path)) => {
            let Some(part_path) = temporary_path else {
                return Err("The temporary download path was not prepared.".to_owned());
            };
            if saved_path.exists() {
                let _ = fs::remove_file(&part_path);
                return Err("The destination file appeared during the download. Choose another name.".to_owned());
            }
            if let Err(error) = fs::rename(&part_path, &saved_path) {
                let _ = fs::remove_file(&part_path);
                return Err(format!("Could not finish the download: {error}"));
            }
            *requested_destination = saved_path.clone();
            Ok((bytes, saved_path))
        }
        Err(error) => {
            if let Some(part_path) = temporary_path { let _ = fs::remove_file(part_path); }
            Err(error)
        }
    }
}

fn direct_file_preview_path(url: &str, folder: &PathBuf) -> PathBuf {
    let candidate = url.split(['?', '#']).next().unwrap_or(url).rsplit('/').next()
        .filter(|p| !p.is_empty()).map(decode_percent_encoding)
        .unwrap_or_else(|| "download".to_owned());
    let candidate = safe_file_component(&candidate);
    let (stem, extension) = file_stem_and_extension(&candidate);
    let filename = match extension {
        Some(ext) => format!("{stem}.{ext}"),
        None => format!("{stem}.bin"),
    };
    folder.join(filename)
}

// ---- Local HTTP bridge server (unchanged) ---------------------------------

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn is_valid_bridge_host(host: &str) -> bool {
    let host = host.trim();
    host.eq_ignore_ascii_case("127.0.0.1:47654")
        || host.eq_ignore_ascii_case("localhost:47654")
}

fn is_extension_origin(origin: &str) -> bool {
    let o = origin.trim();
    o.starts_with("chrome-extension://") || o.starts_with("extension://")
}

fn is_valid_download_url(url: &str) -> bool {
    if url.is_empty() || url.len() > BRIDGE_MAX_URL_LEN { return false; }
    if !(url.starts_with("http://") || url.starts_with("https://")) { return false; }
    if url.chars().any(|c| c.is_control() || c == ' ') { return false; }
    true
}

fn parse_json_url(body: &str) -> Result<String, ()> {
    let body = body.trim();
    if !body.starts_with('{') || !body.ends_with('}') { return Err(()); }
    let inner = &body[1..body.len() - 1];
    let key = "\"url\"";
    let pos = inner.find(key).ok_or(())?;
    let rest = &inner[pos + key.len()..];
    let rest = rest.trim_start().strip_prefix(':').ok_or(())?;
    let rest = rest.trim_start().strip_prefix('"').ok_or(())?;
    let mut value = String::new();
    let mut escaped = false;
    for c in rest.chars() {
        if escaped {
            match c {
                '"' => value.push('"'),
                '\\' => value.push('\\'),
                '/' => value.push('/'),
                'n' => value.push('\n'),
                'r' => value.push('\r'),
                't' => value.push('\t'),
                _ => return Err(()),
            }
            escaped = false;
        } else if c == '\\' { escaped = true; }
        else if c == '"' { return Ok(value); }
        else { value.push(c); }
    }
    Err(())
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn write_cors_response(
    stream: &mut TcpStream, status: u16, status_text: &str, body: &str, origin: &str,
) -> std::io::Result<()> {
    let allow_origin = if origin.is_empty() { "*" } else { origin };
    let response = format!(
        "HTTP/1.1 {status} {status_text}\r\n\
         Content-Type: application/json; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Access-Control-Allow-Origin: {allow_origin}\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type\r\n\
         Access-Control-Max-Age: 600\r\n\
         Vary: Origin\r\n\
         Connection: close\r\n\
         \r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes())?;
    stream.flush()
}

fn handle_bridge_connection(mut stream: TcpStream, sender: Sender<ServerRequest>) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(BRIDGE_READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(BRIDGE_WRITE_TIMEOUT));

    let mut buffer: Vec<u8> = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];

    let header_end = loop {
        let n = match stream.read(&mut chunk) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(_) => return Ok(()),
        };
        buffer.extend_from_slice(&chunk[..n]);
        if buffer.len() > BRIDGE_MAX_HEADER_BYTES {
            let _ = write_cors_response(&mut stream, 413, "Payload Too Large",
                r#"{"ok":false,"error":"Request headers too large"}"#, "");
            return Ok(());
        }
        if let Some(pos) = find_header_end(&buffer) { break pos; }
    };

    let header_text = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let body_start = header_end + 4;

    let mut method = String::new();
    let mut path = String::new();
    let mut host = String::new();
    let mut origin = String::new();
    let mut content_length: Option<usize> = None;

    for (i, line) in header_text.split("\r\n").enumerate() {
        if i == 0 {
            let mut parts = line.split_whitespace();
            method = parts.next().unwrap_or("").to_owned();
            path = parts.next().unwrap_or("").to_owned();
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("host") { host = val.to_owned(); }
            else if key.eq_ignore_ascii_case("origin") { origin = val.to_owned(); }
            else if key.eq_ignore_ascii_case("content-length") {
                if let Ok(n) = val.parse::<usize>() { content_length = Some(n); }
            }
        }
    }

    if !is_valid_bridge_host(&host) {
        let _ = write_cors_response(&mut stream, 403, "Forbidden",
            r#"{"ok":false,"error":"Invalid Host header"}"#, &origin);
        return Ok(());
    }
    if !origin.is_empty() && !is_extension_origin(&origin) {
        let _ = write_cors_response(&mut stream, 403, "Forbidden",
            r#"{"ok":false,"error":"Unauthorized origin"}"#, "");
        return Ok(());
    }

    if method == "OPTIONS" {
        let _ = write_cors_response(&mut stream, 204, "No Content", "", &origin);
        return Ok(());
    }

    let path_only = path.split('?').next().unwrap_or(&path);

    if method == "GET" && path_only == "/ping" {
        let _ = write_cors_response(&mut stream, 200, "OK",
            r#"{"ok":true,"app":"DropLink"}"#, &origin);
        return Ok(());
    }

    if method == "POST" && path_only == "/download" {
        let Some(content_length) = content_length else {
            let _ = write_cors_response(&mut stream, 411, "Length Required",
                r#"{"ok":false,"error":"Content-Length required"}"#, &origin);
            return Ok(());
        };
        if content_length > BRIDGE_MAX_BODY_BYTES {
            let _ = write_cors_response(&mut stream, 413, "Payload Too Large",
                r#"{"ok":false,"error":"Request body too large"}"#, &origin);
            return Ok(());
        }

        while buffer.len() < body_start + content_length {
            let n = match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => break,
            };
            buffer.extend_from_slice(&chunk[..n]);
            if buffer.len() > body_start + BRIDGE_MAX_BODY_BYTES {
                let _ = write_cors_response(&mut stream, 413, "Payload Too Large",
                    r#"{"ok":false,"error":"Request body too large"}"#, &origin);
                return Ok(());
            }
        }
        if buffer.len() < body_start + content_length {
            let _ = write_cors_response(&mut stream, 400, "Bad Request",
                r#"{"ok":false,"error":"Incomplete request body"}"#, &origin);
            return Ok(());
        }

        let body_bytes = &buffer[body_start..body_start + content_length];
        let body_str = match std::str::from_utf8(body_bytes) {
            Ok(s) => s,
            Err(_) => {
                let _ = write_cors_response(&mut stream, 400, "Bad Request",
                    r#"{"ok":false,"error":"Invalid UTF-8 body"}"#, &origin);
                return Ok(());
            }
        };

        let url = match parse_json_url(body_str) {
            Ok(u) => u,
            Err(_) => {
                let _ = write_cors_response(&mut stream, 400, "Bad Request",
                    r#"{"ok":false,"error":"Invalid JSON body"}"#, &origin);
                return Ok(());
            }
        };

        if !is_valid_download_url(&url) {
            let _ = write_cors_response(&mut stream, 400, "Bad Request",
                r#"{"ok":false,"error":"Invalid or unsupported URL"}"#, &origin);
            return Ok(());
        }

        let (response_tx, response_rx) = mpsc::channel();
        if sender.send(ServerRequest { url, response: response_tx }).is_err() {
            let _ = write_cors_response(&mut stream, 503, "Service Unavailable",
                r#"{"ok":false,"error":"Desktop app is not ready"}"#, &origin);
            return Ok(());
        }

        match response_rx.recv_timeout(BRIDGE_GUI_TIMEOUT) {
            Ok(Ok(())) => {
                let _ = write_cors_response(&mut stream, 202, "Accepted",
                    r#"{"ok":true}"#, &origin);
            }
            Ok(Err(reason)) => {
                let body = format!(r#"{{"ok":false,"error":{}}}"#, json_escape(&reason));
                let _ = write_cors_response(&mut stream, 409, "Conflict", &body, &origin);
            }
            Err(_) => {
                let _ = write_cors_response(&mut stream, 504, "Gateway Timeout",
                    r#"{"ok":false,"error":"Desktop did not respond"}"#, &origin);
            }
        }
        return Ok(());
    }

    let _ = write_cors_response(&mut stream, 404, "Not Found",
        r#"{"ok":false,"error":"Not found"}"#, &origin);
    Ok(())
}

fn start_bridge_server(sender: Sender<ServerRequest>) -> Result<(), String> {
    let listener = TcpListener::bind(BRIDGE_ADDR)
        .map_err(|e| format!("Could not start the DropLink bridge on {BRIDGE_ADDR}: {e}"))?;
    thread::spawn(move || {
        for stream in listener.incoming() {
            if let Ok(stream) = stream {
                let sender = sender.clone();
                thread::spawn(move || {
                    let _ = handle_bridge_connection(stream, sender);
                });
            }
        }
    });
    Ok(())
}

// ---- Screenshot helper (unchanged) ----------------------------------------

fn screenshot_path_from_args() -> Option<PathBuf> {
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        if argument == "--screenshot" { return arguments.next().map(PathBuf::from); }
    }
    None
}

fn save_window_png(hwnd: HWND, path: &PathBuf) -> Result<(), String> {
    unsafe {
        let mut rect: Rect = zeroed();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return Err("Could not read the app window bounds.".to_owned());
        }
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if width <= 0 || height <= 0 {
            return Err("The app window has no drawable area.".to_owned());
        }
        let screen_dc = GetDC(ptr::null_mut());
        if screen_dc.is_null() { return Err("Could not access the display.".to_owned()); }
        let memory_dc = CreateCompatibleDC(screen_dc);
        if memory_dc.is_null() {
            ReleaseDC(ptr::null_mut(), screen_dc);
            return Err("Could not prepare the screenshot surface.".to_owned());
        }
        let mut info: BitmapInfo = zeroed();
        info.header = BitmapInfoHeader {
            size: size_of::<BitmapInfoHeader>() as u32,
            width, height: -height, planes: 1, bit_count: 32, compression: 0,
            image_size: (width as u32).saturating_mul(height as u32).saturating_mul(4),
            x_pixels_per_meter: 0, y_pixels_per_meter: 0,
            colors_used: 0, colors_important: 0,
        };
        let mut bits: *mut c_void = ptr::null_mut();
        let bitmap = CreateDIBSection(screen_dc, &info, 0, &mut bits, ptr::null_mut(), 0);
        if bitmap.is_null() || bits.is_null() {
            DeleteDC(memory_dc);
            ReleaseDC(ptr::null_mut(), screen_dc);
            return Err("Could not allocate screenshot pixels.".to_owned());
        }
        let old_bitmap = SelectObject(memory_dc, bitmap);
        let printed = PrintWindow(hwnd, memory_dc, 2);
        GdiFlush();
        SelectObject(memory_dc, old_bitmap);
        DeleteDC(memory_dc);
        ReleaseDC(ptr::null_mut(), screen_dc);
        if printed == 0 {
            DeleteObject(bitmap);
            return Err("Windows could not render the app window into the screenshot.".to_owned());
        }
        let pixel_bytes = std::slice::from_raw_parts(
            bits as *const u8, width as usize * height as usize * 4,
        );
        let result = encode_png(width as usize, height as usize, pixel_bytes).and_then(|png| {
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Could not create the screenshot folder: {e}"))?;
            }
            fs::write(path, png).map_err(|e| format!("Could not save the screenshot: {e}"))
        });
        DeleteObject(bitmap);
        result
    }
}

fn encode_png(width: usize, height: usize, bgra: &[u8]) -> Result<Vec<u8>, String> {
    let expected = width.checked_mul(height).and_then(|s| s.checked_mul(4))
        .ok_or_else(|| "Screenshot dimensions are too large.".to_owned())?;
    if bgra.len() != expected {
        return Err("Screenshot pixel data has an unexpected size.".to_owned());
    }
    let mut raw = Vec::with_capacity(height * (width * 4 + 1));
    for row in bgra.chunks_exact(width * 4) {
        raw.push(0);
        for pixel in row.chunks_exact(4) {
            raw.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
        }
    }
    let mut zlib = vec![0x78, 0x01];
    let mut offset = 0;
    while offset < raw.len() {
        let length = (raw.len() - offset).min(65_535);
        let final_block = offset + length == raw.len();
        zlib.push(if final_block { 1 } else { 0 });
        let len = length as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + length]);
        offset += length;
    }
    let mut a = 1u32;
    let mut b = 0u32;
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&(width as u32).to_be_bytes());
    header.extend_from_slice(&(height as u32).to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    png_chunk(&mut png, b"IHDR", &header);
    png_chunk(&mut png, b"IDAT", &zlib);
    png_chunk(&mut png, b"IEND", &[]);
    Ok(png)
}

fn png_chunk(output: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    output.extend_from_slice(&(data.len() as u32).to_be_bytes());
    output.extend_from_slice(kind);
    output.extend_from_slice(data);
    let mut crc = 0xFFFF_FFFFu32;
    for byte in kind.iter().chain(data) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    output.extend_from_slice(&(!crc).to_be_bytes());
}

// ---- Entry point ----------------------------------------------------------

fn run() -> Result<(), String> {
    unsafe {
        let screenshot_path = screenshot_path_from_args();
        let instance = GetModuleHandleW(ptr::null());
        let class_name = wide("LinkDropWindowClass");
        let window_title = wide("LinkDrop | Direct File Downloader");

        // Register the custom tray message and the Explorer-restart message once.
        WM_TRAYICON_MSG.store(
            RegisterWindowMessageW(wide("DropLinkTrayIcon").as_ptr()),
            Ordering::Relaxed,
        );
        WM_TASKBAR_CREATED_MSG.store(
            RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            Ordering::Relaxed,
        );

        BACKGROUND_BRUSH = CreateSolidBrush(0x0017202A);
        EDIT_BRUSH = CreateSolidBrush(0x00232F3D);

        let class = WndClassExW {
            cb_size: size_of::<WndClassExW>() as u32,
            style: 0x0002 | 0x0001,
            wnd_proc: Some(window_proc),
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon: ptr::null_mut(),
            cursor: LoadCursorW(ptr::null_mut(), 32_512usize as *const u16),
            background: BACKGROUND_BRUSH,
            menu_name: ptr::null(),
            class_name: class_name.as_ptr(),
            icon_small: ptr::null_mut(),
        };

        if RegisterClassExW(&class) == 0 {
            return Err("Could not register the application window.".to_owned());
        }

        let mut state = Box::new(WindowState::new());

        let (server_tx, server_rx) = mpsc::channel::<ServerRequest>();
        match start_bridge_server(server_tx) {
            Ok(()) => { state.server_requests = Some(server_rx); }
            Err(error) => { eprintln!("Warning: {error}"); }
        }

        let hwnd = CreateWindowExW(
            0, class_name.as_ptr(), window_title.as_ptr(), WS_OVERLAPPEDWINDOW,
            0x80000000u32 as i32, 0x80000000u32 as i32, 960, 720,
            ptr::null_mut(), ptr::null_mut(), instance,
            &mut *state as *mut WindowState as *mut c_void,
        );
        if hwnd.is_null() {
            return Err("Could not create the application window.".to_owned());
        }

        if let Some(path) = screenshot_path {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(
                hwnd, 1usize as HWND, 0, 0, 0, 0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            for _ in 0..120 {
                InvalidateRect(hwnd, ptr::null(), 1);
                UpdateWindow(hwnd);
                Sleep(8);
            }
            save_window_png(hwnd, &path)?;
            PostQuitMessage(0);
        } else {
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
        }

        let mut message: Msg = zeroed();
        loop {
            let result = GetMessageW(&mut message, ptr::null_mut(), 0, 0);
            if result <= 0 { break; }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

#[cfg(test)]
mod naming_tests {
    use super::*;

    #[test]
    fn detects_common_file_extensions() {
        assert_eq!(mime_extension("video/mp4; codecs=avc1"), Some("mp4"));
        assert_eq!(mime_extension("audio/mpeg"), Some("mp3"));
        assert_eq!(mime_extension("application/octet-stream"), None);
    }

    #[test]
    fn reads_server_suggested_name_and_sanitizes_it() {
        let suggested = response_filename("attachment; filename*=UTF-8''My%20clip.webm")
            .expect("filename parameter is present");
        assert_eq!(safe_file_component(&suggested), "My clip.webm");
        assert_eq!(safe_file_component("folder\\\u{5c}unsafe:name?.mp4"), "unsafename.mp4");
    }

    #[test]
    fn direct_file_preview_uses_url_filename_and_custom_folder() {
        let folder = PathBuf::from("C:\\Users\\Test\\Videos");
        let preview = direct_file_preview_path(
            "https://media.example.test/clips/Field%20trip.mp4?token=hidden", &folder,
        );
        assert_eq!(preview, folder.join("Field trip.mp4"));
    }

    #[test]
    fn direct_file_preview_falls_back_to_bin_extension() {
        let folder = PathBuf::from("C:\\Users\\Test\\Downloads");
        let preview = direct_file_preview_path("https://example.test/download", &folder);
        assert_eq!(preview, folder.join("download.bin"));
    }

    #[test]
    fn chooses_mime_extension_for_automatic_name() {
        let directory = PathBuf::from("auto-name-check/");
        let chosen = choose_download_path(
            "https://media.example.test/My%20clip", &directory, "video/mp4", "",
        ).expect("automatic path can be derived");
        assert_eq!(chosen, directory.join("My clip.mp4"));
    }

    #[test]
    fn accepts_only_localhost_host_header() {
        assert!(is_valid_bridge_host("127.0.0.1:47654"));
        assert!(is_valid_bridge_host("localhost:47654"));
        assert!(!is_valid_bridge_host("192.168.1.1:47654"));
        assert!(!is_valid_bridge_host(""));
    }

    #[test]
    fn accepts_only_extension_origins() {
        assert!(is_extension_origin("chrome-extension://abcdefghijklmnop"));
        assert!(is_extension_origin("extension://abcdef"));
        assert!(!is_extension_origin("https://example.com"));
    }

    #[test]
    fn rejects_unsafe_download_urls() {
        assert!(is_valid_download_url("https://example.com/file.zip"));
        assert!(is_valid_download_url("http://example.com/file.zip"));
        assert!(!is_valid_download_url("ftp://example.com/file.zip"));
        assert!(!is_valid_download_url("file:///C:/temp/x"));
        assert!(!is_valid_download_url("javascript:alert(1)"));
        assert!(!is_valid_download_url(""));
    }

    #[test]
    fn parses_minimal_json_body() {
        assert_eq!(parse_json_url(r#"{"url":"https://example.com/a.zip"}"#),
                   Ok("https://example.com/a.zip".to_string()));
        assert!(parse_json_url("not json").is_err());
    }

    #[test]
    fn resolves_relative_download_links_from_landing_pages() {
        let html = r#"<html><a class="download" href="/files/setup.exe?token=abc">Download</a></html>"#;
        assert_eq!(extract_download_link("https://example.test/postdownload.html", html),
                   Some("https://example.test/files/setup.exe?token=abc".to_string()));
    }

    #[test]
    fn resolves_relative_paths_and_html_ampersands() {
        let html = r#"<a href="files/archive.zip?a=1&amp;b=2">Download</a>"#;
        assert_eq!(extract_download_link("https://example.test/download/page.html", html),
                   Some("https://example.test/download/files/archive.zip?a=1&b=2".to_string()));
    }

    #[test]
    fn does_not_guess_a_file_when_landing_page_has_no_direct_link() {
        assert_eq!(extract_download_link("https://example.test/page", "<html><p>Please wait</p></html>"), None);
    }

    #[test]
    fn finds_header_terminator() {
        assert_eq!(find_header_end(b"GET / HTTP/1.1\r\nHost: x\r\n\r\nbody"), Some(25));
        assert_eq!(find_header_end(b"no terminator"), None);
    }
}

fn main() {
    if let Err(error) = run() {
        let message = wide(&error);
        let caption = wide("LinkDrop");
        unsafe {
            MessageBoxW(ptr::null_mut(), message.as_ptr(), caption.as_ptr(), 0x10);
        }
    }
}