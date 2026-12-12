//! Whether the computer runs on its battery, for the battery saver.

/// The charge left, in percent, while running on the battery; `None` on mains power or without
/// a battery.
#[cfg(windows)]
pub fn on_battery() -> Option<u8> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    const OFFLINE: u8 = 0;
    const NO_BATTERY: u8 = 128;
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    // 255 means the charge is unknown.
    (status.ACLineStatus == OFFLINE && status.BatteryFlag != NO_BATTERY).then(|| status.BatteryLifePercent.min(100))
}

#[cfg(not(windows))]
pub fn on_battery() -> Option<u8> {
    None
}
