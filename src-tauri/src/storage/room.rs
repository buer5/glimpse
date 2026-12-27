//! Room on the drive `~/.glimpse` is on. When there is hardly any left, what Glimpse only notes for later (which app was
//! in front, what a scan saw, the knowledge index) waits, so that conversations and settings can still be saved.

use std::sync::Mutex;
use std::time::{Duration, Instant};

const LOW_MB: u64 = 300;
/// It is not over before there is clearly more room, or it would come and go.
const ENOUGH_MB: u64 = 600;

/// `None` when Windows does not say.
pub fn free_mb() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let folder = HSTRING::from(crate::storage::config::app_data_dir().as_os_str());
        let mut free = 0u64;
        unsafe { GetDiskFreeSpaceExW(&folder, Some(&mut free), None, None) }.ok()?;
        Some(free / (1024 * 1024))
    }
    #[cfg(not(windows))]
    None
}

fn low(free: Option<u64>, was: bool) -> bool {
    free.is_some_and(|mb| mb < if was { ENOUGH_MB } else { LOW_MB })
}

/// Whether notes for later have to wait.
pub fn is_low() -> bool {
    const LOOK_AGAIN: Duration = Duration::from_secs(20);
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((at, was)) = *last {
        if at.elapsed() < LOOK_AGAIN {
            return was;
        }
    }
    let now = low(free_mb(), last.is_some_and(|(_, was)| was));
    *last = Some((Instant::now(), now));
    now
}

/// "C 盘只剩 180 MB"
pub fn describe() -> String {
    let folder = crate::storage::config::app_data_dir();
    let drive = folder.to_string_lossy().chars().next().unwrap_or('C');
    format!("{drive} 盘只剩 {} MB", free_mb().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_low_ends_only_with_clearly_more_room() {
        assert!(low(Some(200), false) && !low(Some(400), false));
        assert!(low(Some(400), true) && !low(Some(700), true));
        assert!(!low(None, true));
    }

    #[cfg(windows)]
    #[test]
    fn windows_tells_the_room_that_is_left() {
        assert!(free_mb().is_some());
    }
}
