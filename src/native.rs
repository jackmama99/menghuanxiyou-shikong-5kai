//! Windows 后台窗口输入层。只投递消息，不激活窗口。
use crate::layout::Rect;
use std::fmt;

pub const BASE_CLIENT_WIDTH: i32 = 916;
pub const BASE_CLIENT_HEIGHT: i32 = 687;
pub type Hwnd = isize;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InputError {
    UnsupportedPlatform,
    InvalidHandle,
    InvalidDimensions,
    InsufficientWindows(usize),
    InvalidKey(u16),
    WindowApi { operation: &'static str, code: u32 },
}
impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedPlatform => f.write_str("后台窗口输入仅支持 Windows"),
            Self::InvalidHandle => f.write_str("无效的窗口句柄"),
            Self::InvalidDimensions => f.write_str("窗口客户区尺寸无效"),
            Self::InsufficientWindows(count) => {
                write!(f, "需要 5 个游戏窗口，当前只有 {count} 个")
            }
            Self::InvalidKey(k) => write!(f, "无效的虚拟键码 0x{k:04X}"),
            Self::WindowApi { operation, code } => {
                write!(f, "Win32 {operation} 失败（错误码 {code}）")
            }
        }
    }
}
impl std::error::Error for InputError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GameWindow {
    pub hwnd: Hwnd,
    pub pid: u32,
    pub exe: String,
    pub title: String,
}
impl GameWindow {
    pub const fn new(hwnd: Hwnd, pid: u32, exe: String, title: String) -> Self {
        Self {
            hwnd,
            pid,
            exe,
            title,
        }
    }
    pub fn is_alive(&self) -> bool {
        platform::is_alive(self.hwnd)
    }
    pub fn window_rect(&self) -> Result<Rect, InputError> {
        platform::window_rect(self.hwnd)
    }
    pub fn client_rect(&self) -> Result<Rect, InputError> {
        platform::client_rect(self.hwnd)
    }
    pub fn place_client(&self, target: Rect) -> Result<(), InputError> {
        platform::place_client(self.hwnd, target)
    }
    pub fn post_click(&self, x: i32, y: i32) -> Result<(), InputError> {
        platform::post_click(self.hwnd, x, y)
    }
    pub fn post_shortcut(
        &self,
        key: u16,
        alt: bool,
        ctrl: bool,
        shift: bool,
    ) -> Result<(), InputError> {
        platform::post_shortcut(self.hwnd, key, alt, ctrl, shift)
    }
}

pub struct Native;
impl Native {
    pub fn find_game_windows() -> Vec<GameWindow> {
        find_game_windows()
    }
    pub fn find_windows(title: &str, exe: &str) -> Vec<GameWindow> {
        find_windows(title, exe)
    }
    pub fn map_point(x: i32, y: i32, width: i32, height: i32) -> Point {
        map_point(x, y, width, height)
    }
    pub fn arrange_game_windows(work: Rect) -> Result<Vec<GameWindow>, InputError> {
        arrange_game_windows(work)
    }
}
pub fn find_game_windows() -> Vec<GameWindow> {
    find_windows("梦幻西游:时空", "mygame_x64r.exe")
}
pub fn find_windows(title: &str, exe: &str) -> Vec<GameWindow> {
    platform::find_windows(title, exe)
}

/// Arrange five windows using the existing 2+3 layout without activating them.
pub fn arrange_game_windows(work: Rect) -> Result<Vec<GameWindow>, InputError> {
    let windows = find_game_windows();
    if windows.len() < 5 {
        return Err(InputError::InsufficientWindows(windows.len()));
    }
    let layout =
        crate::layout::TileLayout::two_plus_three(work).ok_or(InputError::InvalidDimensions)?;
    for (window, cell) in windows.iter().take(5).zip(layout.cells) {
        window.place_client(cell)?;
    }
    Ok(windows)
}
pub fn map_point(x: i32, y: i32, width: i32, height: i32) -> Point {
    if width <= 0 || height <= 0 {
        return Point::default();
    }
    let px = ((x as f64 * width as f64 / BASE_CLIENT_WIDTH as f64).round()) as i32;
    let py = ((y as f64 * height as f64 / BASE_CLIENT_HEIGHT as f64).round()) as i32;
    Point {
        x: px.clamp(0, width.saturating_sub(1)),
        y: py.clamp(0, height.saturating_sub(1)),
    }
}
pub fn normalize_window_title(title: &str) -> String {
    title
        .replace('：', ":")
        .replace(' ', "")
        .replace('\u{3000}', "")
        .trim()
        .to_string()
}
pub fn post_click(hwnd: Hwnd, x: i32, y: i32) -> Result<(), InputError> {
    platform::post_click(hwnd, x, y)
}
pub fn post_shortcut(
    hwnd: Hwnd,
    key: u16,
    alt: bool,
    ctrl: bool,
    shift: bool,
) -> Result<(), InputError> {
    platform::post_shortcut(hwnd, key, alt, ctrl, shift)
}
#[cfg(windows)]
mod platform {
    use super::{map_point, normalize_window_title, GameWindow, Hwnd, InputError, Point};
    use crate::layout::Rect;
    use std::ffi::{c_void, OsString};
    use std::mem::MaybeUninit;
    use std::os::windows::ffi::OsStringExt;
    use std::path::Path;
    use std::ptr;
    use std::thread;
    use std::time::Duration;
    type Bool = i32;
    type HwndRaw = *mut c_void;
    type Hprocess = *mut c_void;
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct WinRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct WinPoint {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(cb: unsafe extern "system" fn(HwndRaw, isize) -> Bool, l: isize) -> Bool;
        fn GetWindowTextLengthW(h: HwndRaw) -> i32;
        fn GetWindowTextW(h: HwndRaw, s: *mut u16, n: i32) -> i32;
        fn IsWindowVisible(h: HwndRaw) -> Bool;
        fn IsWindow(h: HwndRaw) -> Bool;
        fn IsIconic(h: HwndRaw) -> Bool;
        fn IsHungAppWindow(h: HwndRaw) -> Bool;
        fn GetWindowThreadProcessId(h: HwndRaw, pid: *mut u32) -> u32;
        fn GetClientRect(h: HwndRaw, r: *mut WinRect) -> Bool;
        fn GetWindowRect(h: HwndRaw, r: *mut WinRect) -> Bool;
        fn ClientToScreen(h: HwndRaw, p: *mut WinPoint) -> Bool;
        fn SetWindowPos(h: HwndRaw, a: HwndRaw, x: i32, y: i32, w: i32, hh: i32, f: u32) -> Bool;
        fn PostMessageW(h: HwndRaw, m: u32, w: usize, l: isize) -> Bool;
        fn ShowWindow(h: HwndRaw, c: i32) -> Bool;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(a: u32, i: Bool, p: u32) -> Hprocess;
        fn QueryFullProcessImageNameW(p: Hprocess, f: u32, s: *mut u16, n: *mut u32) -> Bool;
        fn CloseHandle(h: Hprocess) -> Bool;
        fn GetLastError() -> u32;
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const SW_RESTORE: i32 = 9;
    const SWP_NOZORDER: u32 = 4;
    const SWP_NOACTIVATE: u32 = 16;
    const WM_MOUSEMOVE: u32 = 0x200;
    const WM_LBUTTONDOWN: u32 = 0x201;
    const WM_LBUTTONUP: u32 = 0x202;
    const WM_KEYDOWN: u32 = 0x100;
    const WM_KEYUP: u32 = 0x101;
    const WM_SYSKEYDOWN: u32 = 0x104;
    const WM_SYSKEYUP: u32 = 0x105;
    const VK_SHIFT: u16 = 0x10;
    const VK_CONTROL: u16 = 0x11;
    const VK_MENU: u16 = 0x12;
    fn raw(h: Hwnd) -> HwndRaw {
        h as HwndRaw
    }
    fn api(op: &'static str) -> InputError {
        InputError::WindowApi {
            operation: op,
            code: unsafe { GetLastError() },
        }
    }
    fn checked(h: Hwnd) -> Result<HwndRaw, InputError> {
        if h == 0 {
            return Err(InputError::InvalidHandle);
        }
        let r = raw(h);
        if unsafe { IsWindow(r) } == 0 {
            return Err(InputError::InvalidHandle);
        }
        Ok(r)
    }
    pub fn is_alive(h: Hwnd) -> bool {
        if h == 0 {
            return false;
        }
        let r = raw(h);
        unsafe { IsWindow(r) != 0 && IsHungAppWindow(r) == 0 }
    }
    fn rect(r: WinRect) -> Result<Rect, InputError> {
        let w = r.right.saturating_sub(r.left);
        let h = r.bottom.saturating_sub(r.top);
        if w <= 0 || h <= 0 {
            return Err(InputError::InvalidDimensions);
        }
        Ok(Rect::new(r.left, r.top, w, h))
    }
    pub fn window_rect(h: Hwnd) -> Result<Rect, InputError> {
        let r = checked(h)?;
        let mut v = MaybeUninit::uninit();
        if unsafe { GetWindowRect(r, v.as_mut_ptr()) } == 0 {
            return Err(api("GetWindowRect"));
        }
        rect(unsafe { v.assume_init() })
    }
    pub fn client_rect(h: Hwnd) -> Result<Rect, InputError> {
        let r = checked(h)?;
        let mut v = MaybeUninit::uninit();
        if unsafe { GetClientRect(r, v.as_mut_ptr()) } == 0 {
            return Err(api("GetClientRect"));
        }
        let v: WinRect = unsafe { v.assume_init() };
        let w = v.right - v.left;
        let hh = v.bottom - v.top;
        if w <= 0 || hh <= 0 {
            return Err(InputError::InvalidDimensions);
        }
        let mut p = WinPoint { x: 0, y: 0 };
        if unsafe { ClientToScreen(r, &mut p) } == 0 {
            return Err(api("ClientToScreen"));
        }
        Ok(Rect::new(p.x, p.y, w, hh))
    }
    pub fn place_client(h: Hwnd, t: Rect) -> Result<(), InputError> {
        let r = checked(h)?;
        if t.width <= 0 || t.height <= 0 {
            return Err(InputError::InvalidDimensions);
        }
        if unsafe { IsIconic(r) } != 0 {
            unsafe { ShowWindow(r, SW_RESTORE) };
        }
        let mut w = MaybeUninit::uninit();
        let mut c = MaybeUninit::uninit();
        if unsafe { GetWindowRect(r, w.as_mut_ptr()) } == 0 {
            return Err(api("GetWindowRect"));
        };
        if unsafe { GetClientRect(r, c.as_mut_ptr()) } == 0 {
            return Err(api("GetClientRect"));
        };
        let w: WinRect = unsafe { w.assume_init() };
        let c: WinRect = unsafe { c.assume_init() };
        let mut p = WinPoint { x: 0, y: 0 };
        if unsafe { ClientToScreen(r, &mut p) } == 0 {
            return Err(api("ClientToScreen"));
        };
        let cw = c.right - c.left;
        let ch = c.bottom - c.top;
        let chrome_w = w.right - w.left - cw;
        let chrome_h = w.bottom - w.top - ch;
        if cw <= 0 || ch <= 0 || !(0..=180).contains(&chrome_w) || !(0..=240).contains(&chrome_h) {
            return Err(InputError::InvalidDimensions);
        }
        let wx = t.x - (p.x - w.left);
        let wy = t.y - (p.y - w.top);
        if unsafe {
            SetWindowPos(
                r,
                ptr::null_mut(),
                wx,
                wy,
                t.width.saturating_add(chrome_w),
                t.height.saturating_add(chrome_h),
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        } == 0
        {
            return Err(api("SetWindowPos"));
        }
        let a = client_rect(h)?;
        if (a.x - t.x).abs() > 2
            || (a.y - t.y).abs() > 2
            || (a.width - t.width).abs() > 2
            || (a.height - t.height).abs() > 2
        {
            return Err(InputError::WindowApi {
                operation: "验证客户区位置",
                code: 0,
            });
        };
        Ok(())
    }
    fn mouse_lparam(p: Point) -> isize {
        (((p.y as u32 & 0xffff) << 16) | (p.x as u32 & 0xffff)) as isize
    }
    fn post(r: HwndRaw, op: &'static str, m: u32, w: usize, l: isize) -> Result<(), InputError> {
        if unsafe { PostMessageW(r, m, w, l) } == 0 {
            return Err(api(op));
        }
        Ok(())
    }
    pub fn post_click(h: Hwnd, x: i32, y: i32) -> Result<(), InputError> {
        let r = checked(h)?;
        let c = client_rect(h)?;
        let lp = mouse_lparam(map_point(x, y, c.width, c.height));
        post(r, "PostMessageW(WM_MOUSEMOVE)", WM_MOUSEMOVE, 0, lp)?;
        thread::sleep(Duration::from_millis(30));
        post(r, "PostMessageW(WM_LBUTTONDOWN)", WM_LBUTTONDOWN, 1, lp)?;
        thread::sleep(Duration::from_millis(60));
        post(r, "PostMessageW(WM_LBUTTONUP)", WM_LBUTTONUP, 0, lp)
    }
    fn key_lparam(up: bool) -> isize {
        if up {
            0xC000_0001u32 as isize
        } else {
            1
        }
    }
    pub fn post_shortcut(
        h: Hwnd,
        key: u16,
        alt: bool,
        ctrl: bool,
        shift: bool,
    ) -> Result<(), InputError> {
        let r = checked(h)?;
        if key == 0 || key > 0xff {
            return Err(InputError::InvalidKey(key));
        };
        let mut pressed = Vec::new();
        let mut press = |vk: u16, m: u32| -> Result<(), InputError> {
            post(
                r,
                "PostMessageW(按键按下)",
                m,
                vk as usize,
                key_lparam(false),
            )?;
            pressed.push((vk, m));
            Ok(())
        };
        let result = (|| {
            if ctrl {
                press(VK_CONTROL, WM_KEYDOWN)?
            };
            if shift {
                press(VK_SHIFT, WM_KEYDOWN)?
            };
            if alt {
                press(VK_MENU, WM_SYSKEYDOWN)?
            };
            thread::sleep(Duration::from_millis(15));
            let down = if alt { WM_SYSKEYDOWN } else { WM_KEYDOWN };
            let up = if alt { WM_SYSKEYUP } else { WM_KEYUP };
            post(
                r,
                "PostMessageW(目标按键按下)",
                down,
                key as usize,
                key_lparam(false),
            )?;
            thread::sleep(Duration::from_millis(35));
            post(
                r,
                "PostMessageW(目标按键抬起)",
                up,
                key as usize,
                key_lparam(true),
            )
        })();
        for (vk, m) in pressed.into_iter().rev() {
            let um = if m == WM_SYSKEYDOWN {
                WM_SYSKEYUP
            } else {
                WM_KEYUP
            };
            let release = post(
                r,
                "PostMessageW(修饰键抬起)",
                um,
                vk as usize,
                key_lparam(true),
            );
            if result.is_ok() && release.is_err() {
                return release;
            }
        }
        result
    }
    struct EnumContext<'a> {
        wanted_title: String,
        wanted_exe: &'a str,
        windows: Vec<GameWindow>,
    }
    unsafe extern "system" fn enum_proc(h: HwndRaw, l: isize) -> Bool {
        if h.is_null() || l == 0 {
            return 1;
        };
        let c = &mut *(l as *mut EnumContext<'static>);
        if IsWindowVisible(h) == 0 {
            return 1;
        };
        let n = GetWindowTextLengthW(h);
        if n <= 0 || n > 200 {
            return 1;
        };
        let mut b = vec![0u16; (n as usize).saturating_add(1)];
        let got = GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32);
        if got <= 0 {
            return 1;
        };
        let title = String::from_utf16_lossy(&b[..got as usize]);
        if normalize_window_title(&title) != c.wanted_title {
            return 1;
        };
        let mut pid = 0u32;
        if GetWindowThreadProcessId(h, &mut pid) == 0 || pid == 0 {
            return 1;
        };
        let Some(exe) = process_exe_name(pid) else {
            return 1;
        };
        if !exe.eq_ignore_ascii_case(c.wanted_exe) {
            return 1;
        };
        c.windows.push(GameWindow::new(h as Hwnd, pid, exe, title));
        1
    }
    fn process_exe_name(pid: u32) -> Option<String> {
        let p = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if p.is_null() {
            return None;
        };
        let r = (|| {
            let mut b = vec![0u16; 1024];
            let mut n = b.len() as u32;
            if unsafe { QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n) } == 0 || n == 0 {
                return None;
            };
            let s = OsString::from_wide(&b[..n as usize]);
            Path::new(&s).file_name()?.to_str().map(str::to_string)
        })();
        unsafe { CloseHandle(p) };
        r
    }
    pub fn find_windows(title: &str, exe: &str) -> Vec<GameWindow> {
        let mut c = EnumContext {
            wanted_title: normalize_window_title(title),
            wanted_exe: exe,
            windows: Vec::new(),
        };
        unsafe { EnumWindows(enum_proc, &mut c as *mut _ as isize) };
        c.windows.sort_by(|a, b| {
            let ra = a.window_rect().ok();
            let rb = b.window_rect().ok();
            match (ra, rb) {
                (Some(a), Some(b)) => {
                    let y_order = a.y.cmp(&b.y);
                    if (a.y - b.y).abs() > 200 {
                        y_order
                    } else {
                        y_order.then(a.x.cmp(&b.x))
                    }
                }
                _ => a.hwnd.cmp(&b.hwnd),
            }
        });
        c.windows
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{GameWindow, Hwnd, InputError};
    use crate::layout::Rect;
    pub fn is_alive(_: Hwnd) -> bool {
        false
    }
    pub fn window_rect(_: Hwnd) -> Result<Rect, InputError> {
        Err(InputError::UnsupportedPlatform)
    }
    pub fn client_rect(_: Hwnd) -> Result<Rect, InputError> {
        Err(InputError::UnsupportedPlatform)
    }
    pub fn place_client(_: Hwnd, _: Rect) -> Result<(), InputError> {
        Err(InputError::UnsupportedPlatform)
    }
    pub fn post_click(_: Hwnd, _: i32, _: i32) -> Result<(), InputError> {
        Err(InputError::UnsupportedPlatform)
    }
    pub fn post_shortcut(_: Hwnd, _: u16, _: bool, _: bool, _: bool) -> Result<(), InputError> {
        Err(InputError::UnsupportedPlatform)
    }
    pub fn find_windows(_: &str, _: &str) -> Vec<GameWindow> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maps_and_clamps() {
        assert_eq!(map_point(0, 0, 916, 687), Point::new(0, 0));
        assert_eq!(map_point(916, 687, 916, 687), Point::new(915, 686));
        assert_eq!(map_point(-100, -100, 1832, 1374), Point::new(0, 0));
        assert_eq!(map_point(10000, 10000, 916, 687), Point::new(915, 686));
    }
    #[test]
    fn title_normalization() {
        assert_eq!(normalize_window_title(" 梦幻西游：时空　"), "梦幻西游:时空");
        assert_eq!(normalize_window_title("梦幻 西游:时空"), "梦幻西游:时空");
    }
    #[cfg(not(windows))]
    #[test]
    fn unsupported_backend() {
        assert_eq!(
            GameWindow::new(1, 2, "x.exe".into(), "title".into()).client_rect(),
            Err(InputError::UnsupportedPlatform)
        );
        assert!(find_game_windows().is_empty());
    }
}
