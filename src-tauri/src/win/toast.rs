//! Notifications of Windows itself: the banner in the corner and the list in the notification centre.

#[cfg(windows)]
mod imp {
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use windows::core::{w, IInspectable, HSTRING, PCWSTR};
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::Win32::Foundation::ERROR_NOT_FOUND;
    use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    use windows::UI::Notifications::{NotificationSetting, ToastNotification, ToastNotificationManager, ToastNotifier};

    /// What Windows knows the app by: the installer writes it on the Start menu entry.
    const APP_ID: &str = "com.glimpse.companion";
    /// How many earlier ones can still be clicked.
    const KEPT: usize = 30;

    /// A notification calls back only while it is held.
    static SHOWN: Mutex<VecDeque<ToastNotification>> = Mutex::new(VecDeque::new());

    fn notifier() -> windows::core::Result<ToastNotifier> {
        let entry = dirs::data_dir().map(|d| d.join("Microsoft/Windows/Start Menu/Programs/Glimpse.lnk"));
        if !entry.is_some_and(|e| e.exists()) {
            // Started without having been installed: Windows has to be told the name first.
            let key = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{APP_ID}"));
            let name: Vec<u16> = "Glimpse\0".encode_utf16().collect();
            unsafe {
                RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), w!("DisplayName"), REG_SZ.0, Some(name.as_ptr() as *const _), (name.len() * 2) as u32).ok()?;
            }
        }
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))
    }

    /// Why Windows would not show one, if it would not.
    pub fn blocked() -> Option<String> {
        match notifier().and_then(|n| n.Setting()) {
            Ok(NotificationSetting::Enabled) => None,
            Ok(NotificationSetting::DisabledForApplication) => Some("Windows 里关掉了 Glimpse 的通知".into()),
            Ok(NotificationSetting::DisabledForUser) => Some("Windows 里关掉了所有通知".into()),
            Ok(_) => Some("这台电脑的策略不让发通知".into()),
            // Nobody has set anything for an app that has not shown one yet.
            Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => None,
            Err(e) => Some(format!("Windows 的通知用不了：{}", e.message())),
        }
    }

    /// Shows `xml`, in place of the last one with the same `tag`; a click on it runs `open`.
    pub fn show(xml: &str, tag: &str, open: impl Fn() + Send + 'static) -> Result<(), String> {
        let shown = || -> windows::core::Result<ToastNotification> {
            let doc = XmlDocument::new()?;
            doc.LoadXml(&HSTRING::from(xml))?;
            let toast = ToastNotification::CreateToastNotification(&doc)?;
            toast.SetTag(&HSTRING::from(tag))?;
            toast.SetGroup(&HSTRING::from("glimpse"))?;
            toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, _| {
                open();
                Ok(())
            }))?;
            notifier()?.Show(&toast)?;
            Ok(toast)
        };
        let toast = shown().map_err(|e| format!("系统通知没发出去：{}", e.message()))?;
        let mut kept = SHOWN.lock().unwrap();
        kept.push_back(toast);
        if kept.len() > KEPT {
            kept.pop_front();
        }
        Ok(())
    }

    /// The page of Windows' settings that turns them on and off.
    pub fn open_settings() -> Result<(), String> {
        use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let res = unsafe { ShellExecuteW(None, w!("open"), w!("ms-settings:notifications"), None, None, SW_SHOWNORMAL) };
        // Up to 32 it is an error code instead of a handle.
        if res.0 as usize <= 32 {
            return Err("打不开 Windows 的通知设置".into());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod imp {
    const ONLY: &str = "系统通知只支持 Windows";
    pub fn blocked() -> Option<String> {
        Some(ONLY.into())
    }
    pub fn show(_: &str, _: &str, _: impl Fn() + Send + 'static) -> Result<(), String> {
        Err(ONLY.into())
    }
    pub fn open_settings() -> Result<(), String> {
        Err(ONLY.into())
    }
}

pub use imp::{blocked, open_settings, show};
