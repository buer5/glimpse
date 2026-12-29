pub mod annotate;
pub mod apps;
pub mod audio_tools;
pub mod capture;
pub mod computer_input;
pub mod crypto;
pub mod desktops;
pub mod drop_target;
pub mod input_monitor;
pub mod overlay;
pub mod power;
pub mod recorder;
pub mod screen_feed;
pub mod spotlight;
pub mod selection_menu;
pub mod skydive_bar;
pub mod sound;
pub mod toast;
pub mod tts;
pub mod stealth;
pub mod ui_text;
pub mod window_coordinator;

/// Tells the user in a plain Windows box why Glimpse cannot start, and ends.
pub fn say_and_quit(why: &str) -> ! {
    #[cfg(windows)]
    unsafe {
        use windows::core::{w, HSTRING};
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        MessageBoxW(None, &HSTRING::from(why), w!("Glimpse"), MB_OK | MB_ICONERROR);
    }
    #[cfg(not(windows))]
    eprintln!("{why}");
    std::process::exit(1)
}
