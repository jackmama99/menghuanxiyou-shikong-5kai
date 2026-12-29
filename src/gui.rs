//! Rust 原生轻量面板。
//!
//! 面板不直接执行游戏动作，只负责扫描窗口、填写任务目标和启动受控的
//! 单窗口 `--run-ai` 子进程。五路槽位仍保留在核心中，等一路验收后再启用。

#[cfg(not(windows))]
pub fn run() {
    println!("Rust 面板只支持 Windows，请使用 --self-test");
}

#[cfg(windows)]
#[allow(clashing_extern_declarations)]
mod windows_gui {
    use crate::native::find_game_windows;
    use std::ffi::c_void;
    use std::process::{Child, Command};
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::{Mutex, OnceLock};

    type Hwnd = isize;
    type Hinstance = isize;
    type Wparam = usize;
    type Lparam = isize;
    type Lresult = isize;

    const WS_OVERLAPPEDWINDOW: u32 = 0x00CF0000;
    const WS_CHILD: u32 = 0x40000000;
    const WS_VISIBLE: u32 = 0x10000000;
    const WS_BORDER: u32 = 0x00800000;
    const ES_AUTOHSCROLL: u32 = 0x0080;
    const ES_MULTILINE: u32 = 0x0004;
    const ES_AUTOVSCROLL: u32 = 0x0040;
    const ES_READONLY: u32 = 0x0800;
    const BS_PUSHBUTTON: u32 = 0;
    const CW_USEDEFAULT: i32 = 0x80000000u32 as i32;
    const WM_CREATE: u32 = 0x0001;
    const WM_DESTROY: u32 = 0x0002;
    const WM_COMMAND: u32 = 0x0111;
    const IDC_ARROW: usize = 32512;
    const SW_SHOW: i32 = 5;
    const ID_GOAL: isize = 1001;
    const ID_SCAN: usize = 1002;
    const ID_START: usize = 1003;

    #[repr(C)]
    struct WndClassW {
        style: u32,
        proc: Option<unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult>,
        cls_extra: i32,
        wnd_extra: i32,
        instance: Hinstance,
        icon: isize,
        cursor: isize,
        background: isize,
        menu: *const u16,
        name: *const u16,
    }
    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        wparam: Wparam,
        lparam: Lparam,
        time: u32,
        point_x: i32,
        point_y: i32,
        private: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            ex: u32,
            class: *const u16,
            title: *const u16,
            style: u32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            parent: Hwnd,
            menu: isize,
            instance: Hinstance,
            param: *mut c_void,
        ) -> Hwnd;
        fn DefWindowProcW(h: Hwnd, m: u32, w: Wparam, l: Lparam) -> Lresult;
        #[link_name = "ShowWindow"]
        fn gui_show_window(h: Hwnd, cmd: i32) -> i32;
        fn UpdateWindow(h: Hwnd) -> i32;
        fn GetMessageW(msg: *mut Msg, h: Hwnd, min: u32, max: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> Lresult;
        fn PostQuitMessage(code: i32);
        #[link_name = "SetWindowTextW"]
        fn gui_set_window_text_w(h: Hwnd, text: *const u16) -> i32;
        #[link_name = "GetWindowTextLengthW"]
        fn gui_get_window_text_length_w(h: Hwnd) -> i32;
        #[link_name = "GetWindowTextW"]
        fn gui_get_window_text_w(h: Hwnd, text: *mut u16, max: i32) -> i32;
        fn LoadCursorW(instance: Hinstance, name: usize) -> isize;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> Hinstance;
    }

    static LOG_HWND: AtomicIsize = AtomicIsize::new(0);
    static GOAL_HWND: AtomicIsize = AtomicIsize::new(0);
    static TASK_CHILD: OnceLock<Mutex<Option<Child>>> = OnceLock::new();

    fn task_child() -> &'static Mutex<Option<Child>> {
        TASK_CHILD.get_or_init(|| Mutex::new(None))
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }
    fn set_text(hwnd: Hwnd, value: &str) {
        let text = wide(value);
        unsafe {
            gui_set_window_text_w(hwnd, text.as_ptr());
        }
    }
    fn read_text(hwnd: Hwnd) -> String {
        let len = unsafe { gui_get_window_text_length_w(hwnd) };
        if len <= 0 {
            return String::new();
        }
        let mut b = vec![0u16; (len + 1) as usize];
        let n = unsafe { gui_get_window_text_w(hwnd, b.as_mut_ptr(), b.len() as i32) };
        String::from_utf16_lossy(&b[..n.max(0) as usize])
    }
    fn append_log(value: &str) {
        let hwnd = LOG_HWND.load(Ordering::Acquire);
        if hwnd != 0 {
            set_text(hwnd, value)
        }
    }

    unsafe extern "system" fn proc(
        hwnd: Hwnd,
        msg: u32,
        wparam: Wparam,
        lparam: Lparam,
    ) -> Lresult {
        match msg {
            WM_CREATE => {
                let instance = GetModuleHandleW(std::ptr::null());
                let label = wide("AI 任务目标");
                let edit = wide("EDIT");
                let goal = wide("宝图任务");
                let goal_hwnd = CreateWindowExW(
                    0,
                    edit.as_ptr(),
                    goal.as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL,
                    18,
                    18,
                    430,
                    30,
                    hwnd,
                    ID_GOAL,
                    instance,
                    null_mut(),
                );
                GOAL_HWND.store(goal_hwnd, Ordering::Release);
                let button = wide("BUTTON");
                let scan = wide("扫描窗口");
                let start = wide("启动一路 AI");
                CreateWindowExW(
                    0,
                    button.as_ptr(),
                    scan.as_ptr(),
                    WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON,
                    460,
                    18,
                    120,
                    30,
                    hwnd,
                    ID_SCAN as isize,
                    instance,
                    null_mut(),
                );
                CreateWindowExW(
                    0,
                    button.as_ptr(),
                    start.as_ptr(),
                    WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON,
                    590,
                    18,
                    120,
                    30,
                    hwnd,
                    ID_START as isize,
                    instance,
                    null_mut(),
                );
                let static_class = wide("STATIC");
                CreateWindowExW(
                    0,
                    static_class.as_ptr(),
                    label.as_ptr(),
                    WS_CHILD | WS_VISIBLE,
                    18,
                    4,
                    120,
                    18,
                    hwnd,
                    0,
                    instance,
                    null_mut(),
                );
                let log_class = wide("EDIT");
                let initial = wide("Rust AI 面板已启动。先扫描窗口，再启动任务。\r\n");
                let log = CreateWindowExW(
                    0,
                    log_class.as_ptr(),
                    initial.as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_BORDER | ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY,
                    18,
                    64,
                    692,
                    320,
                    hwnd,
                    0,
                    instance,
                    null_mut(),
                );
                LOG_HWND.store(log, Ordering::Release);
                0
            }
            WM_COMMAND => {
                let id = (wparam & 0xffff) as usize;
                match id {
                    ID_SCAN => {
                        let windows = find_game_windows();
                        let mut text = format!("发现 {} 个游戏窗口\r\n", windows.len());
                        for (i, w) in windows.iter().enumerate() {
                            text.push_str(&format!(
                                "{}号 hwnd={} pid={} {}\r\n",
                                i + 1,
                                w.hwnd,
                                w.pid,
                                w.title
                            ));
                        }
                        append_log(&text)
                    }
                    ID_START => {
                        let goal = read_text(GOAL_HWND.load(Ordering::Acquire));
                        if find_game_windows().is_empty() {
                            append_log("未发现游戏窗口，暂不启动。\r\n")
                        } else {
                            append_log(&format!(
                                "准备启动一路 AI，目标：{}\r\n师门任务默认走内置安全流程，其他任务走 AI 适配器。\r\n",
                                goal
                            ));
                            let exe = std::env::current_exe().unwrap_or_default();
                            let base = exe.parent().unwrap_or(std::path::Path::new("."));
                            let reader = base.join("Reader").join("_internal");
                            let adapter = base.join("ai_adapter_example.py");
                            match Command::new(&exe)
                                .args(["--run-ai", &goal])
                                .arg("--reader")
                                .arg(&reader)
                                .arg("--ai-command")
                                .arg(&adapter)
                                .spawn()
                            {
                                Ok(child) => {
                                    if let Ok(mut current) = task_child().lock() {
                                        if let Some(mut old) = current.take() {
                                            let _ = old.kill();
                                            let _ = old.wait();
                                        }
                                        *current = Some(child);
                                    }
                                }
                                Err(error) => {
                                    append_log(&format!("启动一路任务失败：{}\r\n", error))
                                }
                            }
                        }
                    }
                    _ => {}
                };
                0
            }
            WM_DESTROY => {
                if let Ok(mut child) = task_child().lock() {
                    if let Some(mut child) = child.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn run() {
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class = wide("WujiRustAiPanel");
            let window = wide("无极 3.0 Rust AI 一路面板");
            let wc = WndClassW {
                style: 0,
                proc: Some(proc),
                cls_extra: 0,
                wnd_extra: 0,
                instance,
                icon: 0,
                cursor: LoadCursorW(0, IDC_ARROW),
                background: 6,
                menu: std::ptr::null(),
                name: class.as_ptr(),
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                window.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                748,
                450,
                0,
                0,
                instance,
                null_mut(),
            );
            gui_show_window(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
            let mut msg = Msg {
                hwnd: 0,
                message: 0,
                wparam: 0,
                lparam: 0,
                time: 0,
                point_x: 0,
                point_y: 0,
                private: 0,
            };
            while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

#[cfg(windows)]
pub fn run() {
    windows_gui::run();
}
