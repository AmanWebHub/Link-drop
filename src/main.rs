use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::ptr;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

const REFERENCE_CLI_VERSION: &str = "2026.11.23";
const CLI_USAGE_ERROR: i32 = 2;
const CLI_MISSING_YTDLP: i32 = 127;
const DOWNLOAD_BUFFER_BYTES: usize = 64 * 1024;
const WM_CREATE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_COMMAND: u32 = 0x0111;
const WM_TIMER: u32 = 0x0113;
const DOWNLOAD_TIMER_ID: usize = 1;
const PREVIEW_DEBOUNCE_TIMER_ID: usize = 2;
const PREVIEW_POLL_TIMER_ID: usize = 3;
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
const SW_SHOWNOACTIVATE: i32 = 4;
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
const YTDLP_PROGRESS_MARKER: &str = "LINKDROP_PROGRESS:";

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

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(class: *const WndClassExW) -> u16;

    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: HWND,
        menu: HMENU,
        instance: HINSTANCE,
        param: *mut c_void,
    ) -> HWND;

    fn DefWindowProcW(hwnd: HWND, message: UINT, w_param: WPARAM, l_param: LPARAM) -> LRESULT;

    fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    fn LoadCursorW(instance: HINSTANCE, name: *const u16) -> HCURSOR;
    fn ShowWindow(hwnd: HWND, command: i32) -> BOOL;
    fn UpdateWindow(hwnd: HWND) -> BOOL;

    fn GetMessageW(msg: *mut Msg, hwnd: HWND, min: UINT, max: UINT) -> BOOL;

    fn TranslateMessage(msg: *const Msg) -> BOOL;
    fn DispatchMessageW(msg: *const Msg) -> LRESULT;
    fn PostQuitMessage(code: i32);
    fn SetTimer(
        hwnd: HWND,
        event_id: usize,
        elapse: u32,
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
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike_out: u32,
        charset: u32,
        output_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face: *const u16,
    ) -> HFONT;

    fn SelectObject(dc: HDC, object: HGDIOBJ) -> HGDIOBJ;
    fn CreateCompatibleDC(dc: HDC) -> HDC;
    fn DeleteDC(dc: HDC) -> BOOL;

    fn CreateDIBSection(
        dc: HDC,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> HBITMAP;

    fn PrintWindow(hwnd: HWND, dc: HDC, flags: u32) -> BOOL;

    fn SetWindowPos(
        hwnd: HWND,
        insert_after: HWND,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> BOOL;

    fn EnableWindow(hwnd: HWND, enable: BOOL) -> BOOL;
    fn Sleep(milliseconds: u32);
    fn GetDC(hwnd: HWND) -> HDC;
    fn ReleaseDC(hwnd: HWND, dc: HDC) -> i32;

    fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, kind: u32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn GdiFlush() -> BOOL;
}

#[link(name = "comctl32")]
extern "system" {
    fn InitCommonControls();
}

#[link(name = "shell32")]
extern "system" {
    fn SHGetKnownFolderPath(
        folder_id: *const Guid,
        flags: u32,
        token: *mut c_void,
        path: *mut *mut u16,
    ) -> i32;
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
    fn SHGetPathFromIDListEx(
        item: *mut c_void,
        path: *mut u16,
        path_length: u32,
        flags: u32,
    ) -> BOOL;
}

#[link(name = "wininet")]
extern "system" {
    fn InternetOpenW(
        agent: *const u16,
        access_type: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> HINTERNET;

    fn InternetOpenUrlW(
        session: HINTERNET,
        url: *const u16,
        headers: *const u16,
        headers_length: u32,
        flags: u32,
        context: usize,
    ) -> HINTERNET;

    fn InternetCloseHandle(handle: HINTERNET) -> BOOL;

    fn InternetReadFile(
        handle: HINTERNET,
        buffer: *mut c_void,
        bytes_to_read: u32,
        bytes_read: *mut u32,
    ) -> BOOL;

    fn HttpQueryInfoW(
        request: HINTERNET,
        info_level: u32,
        buffer: *mut c_void,
        buffer_length: *mut u32,
        index: *mut u32,
    ) -> BOOL;
}

enum DownloadEvent {
    Progress {
        percent: Option<usize>,
        text: String,
    },
    Finished(Result<(u64, PathBuf), String>),
}

struct PreviewEvent {
    request_id: u64,
    filename: Result<String, String>,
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
    preview_events: Option<Receiver<PreviewEvent>>,
    preview_request_id: u64,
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
            preview_events: None,
            preview_request_id: 0,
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
                Ok(Some(PathBuf::from(std::ffi::OsString::from_wide(
                    &path[..length],
                ))))
            }
        };

        if uninitialize {
            CoUninitialize();
        }
        result
    }
}

unsafe fn refresh_filename_preview(hwnd: HWND, state: &mut WindowState) {
    if state.folder.is_null() || state.url.is_null() || state.destination.is_null() {
        return;
    }

    let entered_folder = get_text(state.folder);
    let entered_folder = entered_folder.trim();
    if !entered_folder.is_empty() {
        state.download_folder = PathBuf::from(entered_folder);
    }

    state.preview_request_id = state.preview_request_id.wrapping_add(1);
    state.preview_events = None;
    KillTimer(hwnd, PREVIEW_DEBOUNCE_TIMER_ID);
    KillTimer(hwnd, PREVIEW_POLL_TIMER_ID);

    if entered_folder.is_empty() {
        set_text(state.destination, "Enter or choose a download folder");
        return;
    }

    let url = get_text(state.url).trim().to_owned();
    let folder = state.download_folder.clone();
    if url.is_empty() {
        set_text(state.destination, "Paste a link to preview its file name");
    } else if is_youtube_url(&url) {
        set_text(
            state.destination,
            &format!("{}\\Looking up video title...", folder.display()),
        );
        SetTimer(hwnd, PREVIEW_DEBOUNCE_TIMER_ID, 450, None);
    } else {
        let preview = direct_media_preview_path(&url, &folder);
        set_text(state.destination, &preview.to_string_lossy());
    }
}

unsafe fn create_control(
    parent: HWND,
    class: &str,
    text: &str,
    style: u32,
    ex_style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    id: usize,
    instance: HINSTANCE,
) -> HWND {
    let class_name = wide(class);
    let text_value = wide(text);

    CreateWindowExW(
        ex_style,
        class_name.as_ptr(),
        text_value.as_ptr(),
        style,
        x,
        y,
        width,
        height,
        parent,
        id as HMENU,
        instance,
        ptr::null_mut(),
    )
}

unsafe fn apply_font(hwnd: HWND, font: HFONT) {
    SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1);
}

unsafe fn create_controls(hwnd: HWND, state: &mut WindowState, instance: HINSTANCE) {
    let normal_face = wide("Segoe UI");

    state.normal_font = CreateFontW(
        -18,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        normal_face.as_ptr(),
    );

    state.heading_font = CreateFontW(
        -31,
        0,
        0,
        0,
        650,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        normal_face.as_ptr(),
    );

    let label_style = WS_CHILD | WS_VISIBLE;
    let edit_style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL;

    let label = |text: &str, x, y, width, height| unsafe {
        create_control(
            hwnd,
            "STATIC",
            text,
            label_style,
            0,
            x,
            y,
            width,
            height,
            0,
            instance,
        )
    };

    let badge = label("LINKDROP  /  DIRECT MEDIA", 58, 34, 400, 25);
    apply_font(badge, state.normal_font);

    let heading = label("Save a media link", 58, 74, 780, 48);
    apply_font(heading, state.heading_font);

    let intro = label(
        "Download a YouTube video or a direct media-file URL to your computer.",
        60,
        127,
        790,
        26,
    );
    apply_font(intro, state.normal_font);

    let url_label = label("MEDIA URL", 60, 192, 260, 24);
    apply_font(url_label, state.normal_font);

    state.url = create_control(
        hwnd,
        "EDIT",
        "",
        edit_style,
        WS_EX_CLIENTEDGE,
        60,
        221,
        820,
        42,
        URL_CONTROL_ID,
        instance,
    );

    apply_font(state.url, state.normal_font);

    let url_hint = wide("https://example.com/media.mp4");
    SendMessageW(state.url, 0x1501, 1, url_hint.as_ptr() as LPARAM);

    let path_label = label("DOWNLOAD FOLDER", 60, 290, 420, 24);
    apply_font(path_label, state.normal_font);

    let default_path = state.download_folder.to_string_lossy().into_owned();

    state.folder = create_control(
        hwnd,
        "EDIT",
        &default_path,
        edit_style,
        WS_EX_CLIENTEDGE,
        60,
        319,
        680,
        42,
        FOLDER_CONTROL_ID,
        instance,
    );
    apply_font(state.folder, state.normal_font);

    state.browse = create_control(
        hwnd,
        "BUTTON",
        "Browse...",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
        0,
        755,
        319,
        125,
        42,
        BROWSE_CONTROL_ID,
        instance,
    );
    apply_font(state.browse, state.normal_font);

    let save_as_label = label("FILE PREVIEW", 60, 373, 420, 24);
    apply_font(save_as_label, state.normal_font);

    state.destination = create_control(
        hwnd,
        "EDIT",
        "Paste a link to preview its file name",
        edit_style | ES_READONLY,
        WS_EX_CLIENTEDGE,
        60,
        401,
        820,
        38,
        0,
        instance,
    );
    apply_font(state.destination, state.normal_font);

    state.download = create_control(
        hwnd,
        "BUTTON",
        "Download media",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
        0,
        60,
        465,
        190,
        48,
        100,
        instance,
    );

    apply_font(state.download, state.normal_font);

    state.progress = create_control(
        hwnd,
        "msctls_progress32",
        "",
        WS_CHILD | WS_VISIBLE,
        0,
        60,
        523,
        820,
        18,
        0,
        instance,
    );

    SendMessageW(state.progress, PBM_SETRANGE32, 0, 100);

    state.status = create_control(
        hwnd,
        "STATIC",
        "Ready. Paste a direct media-file URL to begin.",
        WS_CHILD | WS_VISIBLE,
        0,
        60,
        555,
        820,
        28,
        0,
        instance,
    );

    apply_font(state.status, state.normal_font);

    let note = label(
        "YouTube downloads use yt-dlp; other supported links must point directly to a media file.",
        60,
        600,
        820,
        28,
    );

    apply_font(note, state.normal_font);

    let footer_text = format!(
        "Reference CLI build {REFERENCE_CLI_VERSION}  ·  Your download stays on your device."
    );

    let footer = label(&footer_text, 60, 636, 820, 24);
    apply_font(footer, state.normal_font);
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: UINT,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if message == 0x0081 {
        let create = l_param as *const CreateStructW;

        if !create.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*create).create_params as isize);
        }

        return 1;
    }

    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;

    match message {
        WM_CREATE => {
            InitCommonControls();

            if !state_ptr.is_null() {
                let instance = GetModuleHandleW(ptr::null());
                create_controls(hwnd, &mut *state_ptr, instance);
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

            let stripe = Rect {
                left: 60,
                top: 169,
                right: 880,
                bottom: 171,
            };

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

            if (control_id == URL_CONTROL_ID || control_id == FOLDER_CONTROL_ID)
                && notification_code == EN_CHANGE
                && !state_ptr.is_null()
            {
                refresh_filename_preview(hwnd, &mut *state_ptr);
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
                if state.download_events.is_some() {
                    return 0;
                }

                let url = get_text(state.url).trim().to_owned();
                let folder_text = get_text(state.folder);
                let folder_text = folder_text.trim();
                if folder_text.is_empty() {
                    set_text(state.status, "Choose or enter a download folder first.");
                    return 0;
                }
                let destination = PathBuf::from(folder_text);

                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    set_text(
                        state.status,
                        "Enter a complete HTTP or HTTPS media-file URL.",
                    );
                    return 0;
                }
                EnableWindow(state.url, 0);
                EnableWindow(state.folder, 0);
                EnableWindow(state.browse, 0);
                EnableWindow(state.destination, 0);
                EnableWindow(state.download, 0);
                SendMessageW(state.progress, PBM_SETPOS, 0, 0);
                set_text(state.status, "Connecting to the media server...");

                let (sender, receiver) = mpsc::channel();
                state.download_events = Some(receiver);
                if SetTimer(hwnd, DOWNLOAD_TIMER_ID, 100, None) == 0 {
                    state.download_events = None;
                    EnableWindow(state.url, 1);
                    EnableWindow(state.folder, 1);
                    EnableWindow(state.browse, 1);
                    EnableWindow(state.destination, 1);
                    EnableWindow(state.download, 1);
                    set_text(state.status, "Could not start download progress updates.");
                    return 0;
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
                            if is_youtube_url(&url) {
                                download_with_ytdlp(&url, &destination, &sender)
                            } else {
                                let mut requested_destination = destination;
                                download_direct_media(&url, &mut requested_destination, &sender)
                            }
                        });
                    let _ = sender.send(DownloadEvent::Finished(result));
                });

                0
            } else {
                DefWindowProcW(hwnd, message, w_param, l_param)
            }
        }

        WM_TIMER if w_param == PREVIEW_DEBOUNCE_TIMER_ID && !state_ptr.is_null() => {
            KillTimer(hwnd, PREVIEW_DEBOUNCE_TIMER_ID);
            let state = &mut *state_ptr;
            if state.download_events.is_some() {
                return 0;
            }

            let url = get_text(state.url).trim().to_owned();
            if !is_youtube_url(&url) {
                return 0;
            }

            let request_id = state.preview_request_id;
            let folder = state.download_folder.clone();
            let (sender, receiver) = mpsc::channel();
            state.preview_events = Some(receiver);
            if SetTimer(hwnd, PREVIEW_POLL_TIMER_ID, 100, None) == 0 {
                state.preview_events = None;
                set_text(
                    state.destination,
                    &format!("{}\\YouTube video (title unavailable)", folder.display()),
                );
                return 0;
            }

            thread::spawn(move || {
                let filename = ytdlp_available(None)
                    .ok_or_else(|| {
                        "yt-dlp is unavailable; the title will be shown when downloaded.".to_owned()
                    })
                    .and_then(|engine| youtube_filename_preview(&engine, &url));
                let _ = sender.send(PreviewEvent {
                    request_id,
                    filename,
                });
            });
            0
        }

        WM_TIMER if w_param == PREVIEW_POLL_TIMER_ID && !state_ptr.is_null() => {
            let state = &mut *state_ptr;
            let events = state
                .preview_events
                .as_ref()
                .map(|receiver| receiver.try_iter().collect::<Vec<_>>())
                .unwrap_or_default();

            for event in events {
                if event.request_id != state.preview_request_id || state.download_events.is_some() {
                    continue;
                }
                KillTimer(hwnd, PREVIEW_POLL_TIMER_ID);
                state.preview_events = None;
                match event.filename {
                    Ok(filename) => {
                        let path = state.download_folder.join(safe_file_component(&filename));
                        set_text(state.destination, &path.to_string_lossy());
                    }
                    Err(error) => {
                        set_text(
                            state.destination,
                            &format!(
                                "{}\\YouTube video (title unavailable)",
                                state.download_folder.display()
                            ),
                        );
                        set_text(
                            state.status,
                            &format!("Filename preview unavailable: {error}"),
                        );
                    }
                }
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
        request,
        header | HTTP_QUERY_FLAG_NUMBER,
        &mut value as *mut u32 as *mut c_void,
        &mut length,
        ptr::null_mut(),
    ) != 0
    {
        Some(value)
    } else {
        None
    }
}

unsafe fn query_header(request: HINTERNET, header: u32) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut length = (buffer.len() * size_of::<u16>()) as u32;

    if HttpQueryInfoW(
        request,
        header,
        buffer.as_mut_ptr() as *mut c_void,
        &mut length,
        ptr::null_mut(),
    ) != 0
    {
        let count = (length as usize / size_of::<u16>()).min(buffer.len());
        Some(
            String::from_utf16_lossy(&buffer[..count])
                .trim_matches('\0')
                .to_owned(),
        )
    } else {
        None
    }
}

fn download_folder() -> PathBuf {
    unsafe {
        let mut known_folder_path = ptr::null_mut();
        let result = SHGetKnownFolderPath(
            &FOLDERID_DOWNLOADS,
            0,
            ptr::null_mut(),
            &mut known_folder_path,
        );

        if result >= 0 && !known_folder_path.is_null() {
            let mut length = 0;
            while *known_folder_path.add(length) != 0 {
                length += 1;
            }
            let path = PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(
                known_folder_path,
                length,
            )));
            CoTaskMemFree(known_folder_path as *mut c_void);
            if !path.as_os_str().is_empty() {
                return path;
            }
        }

        if !known_folder_path.is_null() {
            CoTaskMemFree(known_folder_path as *mut c_void);
        }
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
        } else {
            None
        }
    })
}

fn safe_file_component(value: &str) -> String {
    let name = value
        .rsplit(|character| character == '/' || character == char::from(92))
        .next()
        .unwrap_or(value);
    let cleaned: String = name
        .chars()
        .filter(|character| {
            !character.is_control()
                && !matches!(
                    *character as u32,
                    0x3C | 0x3E | 0x3A | 0x22 | 0x2F | 0x5C | 0x7C | 0x3F | 0x2A
                )
        })
        .collect();
    let cleaned = cleaned
        .trim()
        .trim_end_matches(|character| character == '.' || character == ' ');
    if cleaned.is_empty() {
        return "download".to_owned();
    }
    let device_name = cleaned.split('.').next().unwrap_or(cleaned);
    if [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ]
    .iter()
    .any(|reserved| device_name.eq_ignore_ascii_case(reserved))
    {
        format!("_{cleaned}")
    } else {
        cleaned.to_owned()
    }
}

fn file_stem_and_extension(filename: &str) -> (String, Option<String>) {
    match filename.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty()
                && (1..=8).contains(&extension.len())
                && extension.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            (stem.to_owned(), Some(extension.to_ascii_lowercase()))
        }
        _ => (filename.to_owned(), None),
    }
}

fn choose_download_path(
    url: &str,
    requested: &PathBuf,
    content_type: &str,
    content_disposition: &str,
) -> Result<PathBuf, String> {
    let folder = if requested.as_os_str().is_empty() {
        download_folder()
    } else {
        requested.clone()
    };
    let from_header = response_filename(content_disposition);
    let from_url = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .rsplit('/')
        .next()
        .filter(|part| !part.is_empty())
        .map(decode_percent_encoding);
    let url_candidate = from_url.unwrap_or_else(|| "download".to_owned());
    let (_, url_extension) = file_stem_and_extension(&safe_file_component(&url_candidate));
    let candidate = safe_file_component(&from_header.unwrap_or(url_candidate));
    let (stem, candidate_extension) = file_stem_and_extension(&candidate);
    let extension = mime_extension(content_type)
        .map(str::to_owned)
        .or(candidate_extension)
        .or(url_extension)
        .unwrap_or_else(|| "bin".to_owned());
    let stem = safe_file_component(&stem);

    for suffix in 1u32..=10_000 {
        let filename = if suffix == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem} ({suffix}).{extension}")
        };
        let path = folder.join(filename);
        let mut part = path.as_os_str().to_os_string();
        part.push(".part");
        if !path.exists() && !PathBuf::from(part).exists() {
            return Ok(path);
        }
    }
    Err("Could not find an unused automatic filename in the download folder.".to_owned())
}

fn download_direct_media(
    url: &str,
    requested_destination: &mut PathBuf,
    events: &Sender<DownloadEvent>,
) -> Result<(u64, PathBuf), String> {
    if !requested_destination.as_os_str().is_empty()
        && requested_destination.exists()
        && !requested_destination.is_dir()
    {
        return Err("The destination already exists; choose a different file name.".to_owned());
    }

    let mut temporary_path = None;

    let url_wide = wide(url);
    let agent = wide("LinkDrop/0.1");

    let request_result = (|| -> Result<(u64, PathBuf), String> {
        unsafe {
            let session = InternetOpenW(
                agent.as_ptr(),
                INTERNET_OPEN_TYPE_PRECONFIG,
                ptr::null(),
                ptr::null(),
                0,
            );

            if session.is_null() {
                return Err("Could not start the Windows network service.".to_owned());
            }

            let session = InternetHandle(session);

            let request = InternetOpenUrlW(
                session.0,
                url_wide.as_ptr(),
                ptr::null(),
                0,
                INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_UI,
                0,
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
                .unwrap_or_default()
                .to_lowercase();
            let content_disposition =
                query_header(request.0, HTTP_QUERY_CONTENT_DISPOSITION).unwrap_or_default();

            if content_type.starts_with("text/html")
                || content_type.starts_with("application/json")
                || content_type.starts_with("application/vnd.apple.mpegurl")
                || content_type.starts_with("application/x-mpegurl")
            {
                return Err(
                    "This link returned a webpage or playlist, not a media file. Use a direct media-file URL."
                        .to_owned(),
                );
            }

            let selected_destination = choose_download_path(
                url,
                requested_destination,
                &content_type,
                &content_disposition,
            )?;
            let parent = selected_destination
                .parent()
                .filter(|path| !path.as_os_str().is_empty())
                .ok_or_else(|| "Could not determine the download folder.".to_owned())?;
            fs::create_dir_all(parent)
                .map_err(|error| format!("Could not create the save folder: {error}"))?;

            let mut part_name = selected_destination.as_os_str().to_os_string();
            part_name.push(".part");
            let part_path = PathBuf::from(part_name);
            temporary_path = Some(part_path.clone());

            let total = query_number(request.0, HTTP_QUERY_CONTENT_LENGTH).map(u64::from);

            // Exclusively create the temporary file so an existing download is preserved.
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&part_path)
                .map_err(|error| {
                    if error.kind()
                        == std::io::ErrorKind::AlreadyExists
                    {
                        "A temporary download file already exists. Remove it or choose another name."
                            .to_owned()
                    } else {
                        format!(
                            "Could not create the temporary download file: {error}"
                        )
                    }
                })?;

            let mut buffer = [0u8; DOWNLOAD_BUFFER_BYTES];
            let mut received = 0u64;

            loop {
                let mut count = 0u32;

                if InternetReadFile(
                    request.0,
                    buffer.as_mut_ptr() as *mut c_void,
                    buffer.len() as u32,
                    &mut count,
                ) == 0
                {
                    return Err(
                        "The media transfer stopped because the network read failed.".to_owned(),
                    );
                }

                if count == 0 {
                    break;
                }

                file.write_all(&buffer[..count as usize])
                    .map_err(|error| format!("Could not write the downloaded file: {error}"))?;

                received += u64::from(count);

                let (percent, message) = if let Some(total) = total.filter(|size| *size > 0) {
                    let percent = (received.saturating_mul(100) / total).min(100) as usize;
                    (
                        Some(percent),
                        format!(
                            "Downloading... {percent}% ({:.1} / {:.1} MB)",
                            received as f64 / 1_048_576.0,
                            total as f64 / 1_048_576.0
                        ),
                    )
                } else {
                    (
                        None,
                        format!(
                            "Downloading... {:.1} MB received",
                            received as f64 / 1_048_576.0
                        ),
                    )
                };
                let _ = events.send(DownloadEvent::Progress {
                    percent,
                    text: message,
                });
            }

            file.flush()
                .map_err(|error| format!("Could not finish writing the file: {error}"))?;

            if received == 0 {
                return Err("The server returned an empty media file.".to_owned());
            }

            drop(file);

            Ok((received, selected_destination))
        }
    })();

    match request_result {
        Ok((bytes, saved_path)) => {
            let Some(part_path) = temporary_path else {
                return Err("The temporary download path was not prepared.".to_owned());
            };
            if saved_path.exists() {
                let _ = fs::remove_file(&part_path);
                return Err(
                    "The destination file appeared during the download. Choose another name."
                        .to_owned(),
                );
            }

            if let Err(error) = fs::rename(&part_path, &saved_path) {
                let _ = fs::remove_file(&part_path);
                return Err(format!("Could not finish the download: {error}"));
            }

            *requested_destination = saved_path.clone();
            Ok((bytes, saved_path))
        }
        Err(error) => {
            if let Some(part_path) = temporary_path {
                let _ = fs::remove_file(part_path);
            }
            Err(error)
        }
    }
}

fn is_youtube_url(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }

    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority
        .rsplit('@')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches('.')
        .to_ascii_lowercase();

    ["youtube.com", "youtu.be", "youtube-nocookie.com"]
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
}

fn ytdlp_output_template(requested_folder: &PathBuf) -> PathBuf {
    let folder = if requested_folder.as_os_str().is_empty() {
        download_folder()
    } else {
        requested_folder.clone()
    };
    folder.join("%(title)s.%(ext)s")
}

fn direct_media_preview_path(url: &str, folder: &PathBuf) -> PathBuf {
    let candidate = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .rsplit('/')
        .next()
        .filter(|part| !part.is_empty())
        .map(decode_percent_encoding)
        .unwrap_or_else(|| "download".to_owned());
    let candidate = safe_file_component(&candidate);
    let (stem, extension) = file_stem_and_extension(&candidate);
    let filename = match extension {
        Some(extension) => format!("{stem}.{extension}"),
        None => format!("{stem}.bin"),
    };
    folder.join(filename)
}

fn youtube_filename_preview(engine: &PathBuf, url: &str) -> Result<String, String> {
    let output = Command::new(engine)
        .arg("--quiet")
        .arg("--no-warnings")
        .arg("--no-playlist")
        .arg("--windows-filenames")
        .arg("--get-filename")
        .arg("-o")
        .arg("%(title)s.%(ext)s")
        .arg(url)
        .output()
        .map_err(|error| format!("Could not inspect the video link: {error}"))?;

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if error.is_empty() {
            "yt-dlp could not determine the video filename yet.".to_owned()
        } else {
            error
        });
    }

    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "yt-dlp did not return a video filename.".to_owned())
}

fn find_ytdlp(explicit: Option<&PathBuf>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        if path.is_file() {
            return Some(path.clone());
        }
    }

    if let Some(path) = std::env::var_os("YT_DLP_PATH") {
        let path = PathBuf::from(path);

        if path.is_file() {
            return Some(path);
        }
    }

    if let Ok(executable) = std::env::current_exe() {
        for ancestor in executable.ancestors() {
            let candidate = ancestor.join("bin").join("yt-dlp.exe");

            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

fn ytdlp_available(explicit: Option<&PathBuf>) -> Option<PathBuf> {
    if let Some(path) = find_ytdlp(explicit) {
        return Some(path);
    }

    let check = Command::new("yt-dlp.exe")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    if matches!(check, Ok(status) if status.success()) {
        return Some(PathBuf::from("yt-dlp.exe"));
    }

    let check = Command::new("yt-dlp")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    if matches!(check, Ok(status) if status.success()) {
        return Some(PathBuf::from("yt-dlp"));
    }

    None
}

fn add_format_selection(command: &mut Command, format: Option<&str>) {
    if let Some(format) = format {
        command.arg("-f").arg(format);
    }
}

fn parse_ytdlp_progress(line: &str) -> Option<usize> {
    let (_, progress) = line.split_once(YTDLP_PROGRESS_MARKER)?;
    let percent_end = progress.find('%')?;
    let value = progress[..percent_end].trim().parse::<f32>().ok()?;
    if !value.is_finite() {
        return None;
    }
    Some(value.clamp(0.0, 100.0).round() as usize)
}

fn record_ytdlp_output(
    is_stderr: bool,
    line: String,
    stdout_lines: &mut Vec<String>,
    stderr_lines: &mut Vec<String>,
    events: &Sender<DownloadEvent>,
) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }

    if is_stderr {
        if stderr_lines.len() == 64 {
            stderr_lines.remove(0);
        }
        stderr_lines.push(trimmed.to_owned());
    } else {
        stdout_lines.push(trimmed.to_owned());
    }

    if let Some(percent) = parse_ytdlp_progress(trimmed) {
        let visible_percent = percent.min(99);
        let _ = events.send(DownloadEvent::Progress {
            percent: Some(visible_percent),
            text: format!("Downloading YouTube video... {visible_percent}%"),
        });
    }
}

fn download_with_ytdlp(
    url: &str,
    destination: &PathBuf,
    events: &Sender<DownloadEvent>,
) -> Result<(u64, PathBuf), String> {
    let Some(engine) = ytdlp_available(None) else {
        return Err(
            "yt-dlp is required for YouTube downloads. Install yt-dlp or set YT_DLP_PATH to its executable."
                .to_owned(),
        );
    };

    if !destination.is_dir() {
        return Err(format!(
            "The Downloads folder is unavailable: {}",
            destination.display()
        ));
    }

    let output_template = ytdlp_output_template(destination);
    let _ = events.send(DownloadEvent::Progress {
        percent: None,
        text: "Running yt-dlp. This may take a few minutes...".to_owned(),
    });

    let mut command = Command::new(engine);
    command
        .arg("--no-playlist")
        .arg("--no-overwrites")
        .arg("--windows-filenames")
        .arg("--newline")
        .arg("--progress")
        .arg("--progress-template")
        .arg(format!(
            "download:{YTDLP_PROGRESS_MARKER}%(progress._percent_str)s"
        ))
        .arg("--print")
        .arg("after_move:filepath")
        .arg("-o")
        .arg(output_template)
        .arg(url);

    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not run yt-dlp: {error}"))?;

    let (tx, rx) = mpsc::channel::<(bool, String)>();
    let stdout_reader = child.stdout.take().map(|stdout| {
        let tx_stdout = tx.clone();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut bytes = Vec::new();
            loop {
                bytes.clear();
                let count = reader.read_until(b'\n', &mut bytes)?;
                if count == 0 {
                    break;
                }
                let line = String::from_utf8_lossy(&bytes)
                    .trim_end_matches(['\r', '\n'])
                    .to_owned();
                if tx_stdout.send((false, line)).is_err() {
                    break;
                }
            }
            Ok::<(), std::io::Error>(())
        })
    });
    let stderr_reader = child.stderr.take().map(|stderr| {
        let tx_stderr = tx.clone();
        thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut bytes = Vec::new();
            loop {
                bytes.clear();
                let count = reader.read_until(b'\n', &mut bytes)?;
                if count == 0 {
                    break;
                }
                let line = String::from_utf8_lossy(&bytes)
                    .trim_end_matches(['\r', '\n'])
                    .to_owned();
                if tx_stderr.send((true, line)).is_err() {
                    break;
                }
            }
            Ok::<(), std::io::Error>(())
        })
    });
    drop(tx);

    let mut stdout_lines = Vec::new();
    let mut stderr_lines = Vec::new();
    let status_result = loop {
        for (is_stderr, line) in rx.try_iter() {
            record_ytdlp_output(
                is_stderr,
                line,
                &mut stdout_lines,
                &mut stderr_lines,
                events,
            );
        }

        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("Could not monitor yt-dlp: {error}"));
            }
        }
    };

    let mut reader_errors = Vec::new();
    for reader in [stdout_reader, stderr_reader].into_iter().flatten() {
        match reader.join() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => reader_errors.push(error.to_string()),
            Err(_) => reader_errors.push("an output reader thread stopped unexpectedly".to_owned()),
        }
    }

    for (is_stderr, line) in rx.try_iter() {
        record_ytdlp_output(
            is_stderr,
            line,
            &mut stdout_lines,
            &mut stderr_lines,
            events,
        );
    }

    let status_result = status_result?;
    if !status_result.success() {
        let details = stderr_lines
            .iter()
            .rev()
            .take(8)
            .rev()
            .cloned()
            .collect::<Vec<_>>()
            .join(" | ");
        let details: String = details
            .chars()
            .rev()
            .take(900)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let code = status_result
            .code()
            .map(|code| code.to_string())
            .unwrap_or_else(|| "unknown".to_owned());
        return Err(if details.is_empty() {
            format!("yt-dlp exited with status {code}.")
        } else {
            format!("yt-dlp exited with status {code}: {details}")
        });
    }

    if !reader_errors.is_empty() {
        return Err(format!(
            "Could not capture all yt-dlp output: {}",
            reader_errors.join("; ")
        ));
    }

    let saved_path = stdout_lines
        .iter()
        .rev()
        .map(|line| PathBuf::from(line))
        .find(|path| path.is_file())
        .ok_or_else(|| "yt-dlp completed but did not report a saved video file.".to_owned())?;
    let size = fs::metadata(&saved_path)
        .map_err(|error| format!("Could not read the downloaded video: {error}"))?
        .len();

    Ok((size, saved_path))
}

fn print_help() {
    println!("LinkDrop media downloader {}", REFERENCE_CLI_VERSION);

    println!("Usage:");

    println!(
        "  linkdrop.exe <URL> [--output <file/template>] [--format <format>] [--extract-audio] [--audio-format <format>] [--yt-dlp-path <file.exe>]"
    );

    println!("  Without --output, saves to Downloads\\\\%(title)s.%(ext)s");
    println!("  linkdrop.exe --help");
    println!("  linkdrop.exe --version");
    println!("  linkdrop.exe --screenshot <file.png>");
}

fn run_cli(arguments: &[String]) -> i32 {
    if arguments.is_empty() {
        return -1;
    }

    if arguments
        .iter()
        .any(|argument| argument == "--help" || argument == "-h")
    {
        print_help();
        return 0;
    }

    if arguments
        .iter()
        .any(|argument| argument == "--version" || argument == "-v")
    {
        println!("LinkDrop {}", REFERENCE_CLI_VERSION);
        return 0;
    }

    let mut url = None;
    let mut output = None;
    let mut format = None;
    let mut extract_audio = false;
    let mut audio_format = None;
    let mut explicit_engine = None;

    let mut index = 0;

    while index < arguments.len() {
        match arguments[index].as_str() {
            "--output" | "-o" => {
                index += 1;

                if index >= arguments.len() {
                    eprintln!("Missing value for --output.");
                    return CLI_USAGE_ERROR;
                }

                output = Some(PathBuf::from(&arguments[index]));
            }

            "--format" | "-f" => {
                index += 1;

                if index >= arguments.len() {
                    eprintln!("Missing value for --format.");
                    return CLI_USAGE_ERROR;
                }

                format = Some(arguments[index].clone());
            }

            "--extract-audio" | "-x" => {
                extract_audio = true;
            }

            "--audio-format" => {
                index += 1;

                if index >= arguments.len() {
                    eprintln!("Missing value for --audio-format.");
                    return CLI_USAGE_ERROR;
                }

                audio_format = Some(arguments[index].clone());
            }

            "--yt-dlp-path" => {
                index += 1;

                if index >= arguments.len() {
                    eprintln!("Missing value for --yt-dlp-path.");
                    return CLI_USAGE_ERROR;
                }

                explicit_engine = Some(PathBuf::from(&arguments[index]));
            }

            "--screenshot" => {
                index += 1;

                if index >= arguments.len() {
                    eprintln!("Missing value for --screenshot.");
                    return CLI_USAGE_ERROR;
                }
            }

            argument if argument.starts_with('-') => {
                eprintln!("Unknown option: {argument}");
                print_help();
                return CLI_USAGE_ERROR;
            }

            argument => {
                if url.is_none() {
                    url = Some(argument.to_owned());
                }
            }
        }

        index += 1;
    }

    let Some(url) = url else {
        eprintln!("A URL is required.");
        print_help();
        return CLI_USAGE_ERROR;
    };

    let destination = output.unwrap_or_else(|| download_folder().join("%(title)s.%(ext)s"));

    let Some(engine) = ytdlp_available(explicit_engine.as_ref()) else {
        eprintln!("yt-dlp was not found. Set YT_DLP_PATH or use --yt-dlp-path.");

        return CLI_MISSING_YTDLP;
    };

    if let Some(parent) = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
    {
        if let Err(error) = fs::create_dir_all(parent) {
            eprintln!("Could not create output folder: {error}");
            return 1;
        }
    }

    let mut command = Command::new(engine);

    command
        .arg("--no-playlist")
        .arg("--no-overwrites")
        .arg("--windows-filenames");
    add_format_selection(&mut command, format.as_deref());

    if extract_audio {
        command.arg("-x");

        if let Some(audio_format) = audio_format {
            command.arg("--audio-format").arg(audio_format);
        }
    }

    command
        .arg("-o")
        .arg(destination)
        .arg(url)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    match command.status() {
        Ok(status) => status.code().unwrap_or(1),

        Err(error) => {
            eprintln!("Could not run yt-dlp: {error}");
            1
        }
    }
}

fn screenshot_path_from_args() -> Option<PathBuf> {
    let mut arguments = std::env::args().skip(1);

    while let Some(argument) = arguments.next() {
        if argument == "--screenshot" {
            return arguments.next().map(PathBuf::from);
        }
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

        if screen_dc.is_null() {
            return Err("Could not access the display.".to_owned());
        }

        let memory_dc = CreateCompatibleDC(screen_dc);

        if memory_dc.is_null() {
            ReleaseDC(ptr::null_mut(), screen_dc);

            return Err("Could not prepare the screenshot surface.".to_owned());
        }

        let mut info: BitmapInfo = zeroed();

        info.header = BitmapInfoHeader {
            size: size_of::<BitmapInfoHeader>() as u32,
            width,
            height: -height,
            planes: 1,
            bit_count: 32,
            compression: 0,
            image_size: (width as u32)
                .saturating_mul(height as u32)
                .saturating_mul(4),
            x_pixels_per_meter: 0,
            y_pixels_per_meter: 0,
            colors_used: 0,
            colors_important: 0,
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

        let pixel_bytes =
            std::slice::from_raw_parts(bits as *const u8, width as usize * height as usize * 4);

        let result = encode_png(width as usize, height as usize, pixel_bytes).and_then(|png| {
            if let Some(parent) = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("Could not create the screenshot folder: {error}"))?;
            }

            fs::write(path, png).map_err(|error| format!("Could not save the screenshot: {error}"))
        });

        DeleteObject(bitmap);

        result
    }
}

fn encode_png(width: usize, height: usize, bgra: &[u8]) -> Result<Vec<u8>, String> {
    let expected = width
        .checked_mul(height)
        .and_then(|size| size.checked_mul(4))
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
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }

    output.extend_from_slice(&(!crc).to_be_bytes());
}

fn run() -> Result<(), String> {
    unsafe {
        let screenshot_path = screenshot_path_from_args();

        let instance = GetModuleHandleW(ptr::null());

        let class_name = wide("LinkDropWindowClass");
        let window_title = wide("LinkDrop | Media Downloader");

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

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            window_title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            0x80000000u32 as i32,
            0x80000000u32 as i32,
            960,
            720,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            &mut *state as *mut WindowState as *mut c_void,
        );

        if hwnd.is_null() {
            return Err("Could not create the application window.".to_owned());
        }

        if let Some(path) = screenshot_path {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);

            SetWindowPos(
                hwnd,
                1usize as HWND,
                0,
                0,
                0,
                0,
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
            ShowWindow(hwnd, 5);
            UpdateWindow(hwnd);
        }

        let mut message: Msg = zeroed();

        loop {
            let result = GetMessageW(&mut message, ptr::null_mut(), 0, 0);

            if result <= 0 {
                break;
            }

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
    fn uses_ytdlp_default_format_when_format_is_not_requested() {
        let mut command = Command::new("yt-dlp");
        add_format_selection(&mut command, None);
        assert_eq!(command.get_args().count(), 0);
    }

    #[test]
    fn forwards_an_explicit_format_selection() {
        let mut command = Command::new("yt-dlp");
        add_format_selection(&mut command, Some("bestvideo"));
        let args = command
            .get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(args, ["-f", "bestvideo"]);
    }

    #[test]
    fn detects_common_media_extensions() {
        assert_eq!(mime_extension("video/mp4; codecs=avc1"), Some("mp4"));
        assert_eq!(mime_extension("audio/mpeg"), Some("mp3"));
        assert_eq!(mime_extension("application/octet-stream"), None);
    }

    #[test]
    fn reads_server_suggested_name_and_sanitizes_it() {
        let suggested = response_filename("attachment; filename*=UTF-8''My%20clip.webm")
            .expect("filename parameter is present");
        assert_eq!(safe_file_component(&suggested), "My clip.webm");
        assert_eq!(
            safe_file_component("folder\\\u{5c}unsafe:name?.mp4"),
            "unsafename.mp4"
        );
    }

    #[test]
    fn recognizes_youtube_video_hosts_without_matching_spoofed_domains() {
        assert!(is_youtube_url("https://www.youtube.com/watch?v=abc"));
        assert!(is_youtube_url("https://youtu.be/abc"));
        assert!(is_youtube_url("https://music.youtube.com/watch?v=abc"));
        assert!(!is_youtube_url(
            "https://youtube.com.example.org/watch?v=abc"
        ));
        assert!(!is_youtube_url("file://youtube.com/video"));
    }

    #[test]
    fn youtube_output_defaults_to_title_template_in_downloads() {
        let output = ytdlp_output_template(&PathBuf::new());
        assert!(output.ends_with("%(title)s.%(ext)s"));
        assert!(output.to_string_lossy().contains("Downloads"));
        assert_eq!(output.file_name().unwrap(), "%(title)s.%(ext)s");
        assert_eq!(output.parent().unwrap().file_name().unwrap(), "Downloads");
    }

    #[test]
    fn youtube_output_template_uses_the_selected_folder() {
        let folder = PathBuf::from("C:\\Users\\Test\\Videos");
        let output = ytdlp_output_template(&folder);
        assert_eq!(output, folder.join("%(title)s.%(ext)s"));
    }

    #[test]
    fn direct_media_preview_uses_url_filename_and_custom_folder() {
        let folder = PathBuf::from("C:\\Users\\Test\\Videos");
        let preview = direct_media_preview_path(
            "https://media.example.test/clips/Field%20trip.mp4?token=hidden",
            &folder,
        );
        assert_eq!(preview, folder.join("Field trip.mp4"));
    }

    #[test]
    fn direct_media_preview_falls_back_to_bin_extension() {
        let folder = PathBuf::from("C:\\Users\\Test\\Downloads");
        let preview = direct_media_preview_path("https://example.test/download", &folder);
        assert_eq!(preview, folder.join("download.bin"));
    }

    #[test]
    fn parses_marked_ytdlp_progress_and_ignores_unknown_values() {
        assert_eq!(parse_ytdlp_progress("LINKDROP_PROGRESS: 42.3%"), Some(42));
        assert_eq!(parse_ytdlp_progress("LINKDROP_PROGRESS:100%"), Some(100));
        assert_eq!(parse_ytdlp_progress("LINKDROP_PROGRESS:NA%"), None);
        assert_eq!(parse_ytdlp_progress("[Merger] 73%"), None);
    }

    #[test]
    fn progress_is_held_below_complete_until_success() {
        let (sender, receiver) = mpsc::channel();
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        record_ytdlp_output(
            true,
            "LINKDROP_PROGRESS:100%".to_owned(),
            &mut stdout,
            &mut stderr,
            &sender,
        );
        match receiver.try_recv().expect("progress event was sent") {
            DownloadEvent::Progress { percent, .. } => assert_eq!(percent, Some(99)),
            DownloadEvent::Finished(_) => panic!("expected a progress event"),
        }
    }

    #[test]
    fn chooses_mime_extension_for_automatic_name() {
        let directory = PathBuf::from("auto-name-check/");
        let chosen = choose_download_path(
            "https://media.example.test/My%20clip",
            &directory,
            "video/mp4",
            "",
        )
        .expect("automatic path can be derived");
        assert_eq!(chosen, directory.join("My clip.mp4"));
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();

    if !arguments.is_empty() {
        if arguments[0] == "--help"
            || arguments[0] == "-h"
            || arguments[0] == "--version"
            || arguments[0] == "-v"
            || arguments[0].starts_with("http://")
            || arguments[0].starts_with("https://")
            || arguments[0] == "--format"
            || arguments[0] == "-f"
            || arguments[0] == "--output"
            || arguments[0] == "-o"
            || arguments[0] == "--extract-audio"
            || arguments[0] == "-x"
            || arguments[0] == "--audio-format"
            || arguments[0] == "--yt-dlp-path"
        {
            if arguments[0] != "--screenshot" {
                std::process::exit(run_cli(&arguments));
            }
        }
    }

    if let Err(error) = run() {
        let message = wide(&error);
        let caption = wide("LinkDrop");

        unsafe {
            MessageBoxW(ptr::null_mut(), message.as_ptr(), caption.as_ptr(), 0x10);
        }
    }
}
