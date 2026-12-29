//! The programs of the Start menu, by name.

use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub name: String,
    /// What Windows starts it by, under `shell:AppsFolder`.
    id: String,
}

/// Other names people use, the first of a row being no more right than the rest.
const ALSO_CALLED: &[&[&str]] = &[
    &["记事本", "notepad"],
    &["计算器", "calculator", "calc"],
    &["画图", "paint", "mspaint"],
    &["设置", "系统设置", "settings"],
    &["文件资源管理器", "资源管理器", "文件管理器", "file explorer", "explorer"],
    &["终端", "命令行", "terminal", "windows terminal"],
    &["visual studio code", "vscode", "vs code"],
    &["微信", "wechat", "weixin"],
    &["谷歌浏览器", "google chrome", "chrome"],
    &["microsoft edge", "edge"],
    &["浏览器", "google chrome", "microsoft edge", "firefox"],
    &["powerpoint", "ppt"],
    &["应用商店", "microsoft store"],
    &["截图工具", "截图", "snipping tool"],
    &["任务管理器", "task manager"],
];

static KNOWN: Mutex<Vec<App>> = Mutex::new(Vec::new());

/// Reads the list ahead of the first question: the first time takes the shell a second or two.
pub fn warm() {
    std::thread::spawn(|| {
        let mut known = KNOWN.lock().unwrap();
        if known.is_empty() {
            *known = installed();
        }
    });
}

/// The program called `query`. The list is read again when it is not in the one from before.
pub fn find(query: &str) -> Option<App> {
    let mut known = KNOWN.lock().unwrap();
    if let Some(app) = best(query, &known) {
        return Some(app);
    }
    *known = installed();
    best(query, &known)
}

fn best(query: &str, apps: &[App]) -> Option<App> {
    let asked = query.trim().to_lowercase();
    let asked = asked.trim_end_matches(".exe");
    let mut names = vec![asked];
    names.extend(ALSO_CALLED.iter().filter(|row| row.contains(&asked)).flat_map(|row| row.iter().copied()).filter(|n| *n != asked));
    let rank = |app: &App, name: &str| {
        let own = app.name.to_lowercase();
        if ["卸载", "uninstall"].iter().any(|w| own.contains(w)) {
            return None;
        }
        // A word of two letters is part of too many names.
        let part = name.chars().count() >= if name.is_ascii() { 3 } else { 2 };
        match () {
            _ if own == name => Some(0),
            _ if part && own.starts_with(name) => Some(1),
            _ if part && own.contains(name) => Some(2),
            _ => None,
        }
    };
    names.iter().find_map(|name| {
        apps.iter().filter_map(|a| Some(((rank(a, name)?, a.name.chars().count()), a))).min_by_key(|(r, _)| *r).map(|(_, a)| a.clone())
    })
}

#[cfg(windows)]
fn installed() -> Vec<App> {
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{
        FOLDERID_AppsFolder, IEnumShellItems, IShellItem, SHGetKnownFolderItem, BHID_EnumItems, KF_FLAG_DEFAULT, SIGDN,
        SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
    };
    unsafe fn name(item: &IShellItem, kind: SIGDN) -> Option<String> {
        let raw = item.GetDisplayName(kind).ok()?;
        let s = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        s
    }
    // The shell wants a thread of its own kind; the caller's may be the other.
    std::thread::spawn(|| unsafe {
        let inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let read = || -> windows::core::Result<Vec<App>> {
            let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            let mut out = Vec::new();
            loop {
                let mut one = [None];
                let mut got = 0;
                if items.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
                    return Ok(out);
                }
                let Some(item) = one[0].take() else { continue };
                if let (Some(name), Some(id)) = (name(&item, SIGDN_NORMALDISPLAY), name(&item, SIGDN_PARENTRELATIVEPARSING)) {
                    out.push(App { name, id });
                }
            }
        };
        let out = read().unwrap_or_default();
        if inited {
            CoUninitialize();
        }
        out
    })
    .join()
    .unwrap_or_default()
}

#[cfg(not(windows))]
fn installed() -> Vec<App> {
    Vec::new()
}

/// Starts it the way a double click in the Start menu does.
pub fn start(app: &App) -> Result<(), String> {
    run(&format!("shell:AppsFolder\\{}", app.id), &app.name)
}

/// Starts a program by its file, for one that is not in the Start menu.
pub fn start_file(path: &str) -> Result<(), String> {
    run(path, path)
}

fn run(target: &str, name: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::core::{w, HSTRING};
        use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let target = HSTRING::from(target);
        let res = unsafe { ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOWNORMAL) };
        // Up to 32 it is an error code instead of a handle.
        if res.0 as usize <= 32 {
            return Err(format!("打不开{name}（{}）", res.0 as usize));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        Err(format!("打不开{name}：只支持 Windows"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_found_by_the_names_people_use() {
        let apps: Vec<App> = ["Notepad++", "Notepad", "Visual Studio Code", "Visual Studio 2022", "卸载微信", "微信", "Google Chrome", "QQ音乐", "QQ"]
            .iter()
            .map(|n| App { name: n.to_string(), id: n.to_string() })
            .collect();
        let name = |q: &str| best(q, &apps).map(|a| a.name);
        assert_eq!(name("记事本").as_deref(), Some("Notepad"));
        assert_eq!(name("notepad.exe").as_deref(), Some("Notepad"));
        assert_eq!(name("VSCode").as_deref(), Some("Visual Studio Code"));
        assert_eq!(name("WeChat").as_deref(), Some("微信"));
        assert_eq!(name("浏览器").as_deref(), Some("Google Chrome"));
        assert_eq!(name("qq").as_deref(), Some("QQ"));
        assert_eq!(name("并不存在"), None);
    }

    #[test]
    #[ignore = "needs a desktop"]
    fn the_start_menu_can_be_read() {
        let started = std::time::Instant::now();
        let apps = installed();
        println!("{} 个应用，{:?}；记事本 → {:?}", apps.len(), started.elapsed(), find("记事本"));
        assert!(apps.len() > 10 && find("记事本").is_some());
    }
}
