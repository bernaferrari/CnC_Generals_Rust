//! Host mouse settings shared by world selection and UI controls.

/// Read the current system interval in milliseconds. Callers choose when to
/// sample the setting and which fallback to use when it is unavailable.
pub fn double_click_time_ms() -> Option<u64> {
    #[cfg(windows)]
    {
        // SAFETY: GetDoubleClickTime is a parameterless user32 settings query.
        let ms = unsafe { winapi::um::winuser::GetDoubleClickTime() };
        (ms > 0).then_some(u64::from(ms))
    }
    #[cfg(target_os = "macos")]
    {
        interval_ms(objc2_app_kit::NSEvent::doubleClickInterval())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

#[cfg(any(target_os = "macos", test))]
fn interval_ms(seconds: f64) -> Option<u64> {
    (seconds.is_finite() && seconds > 0.0).then(|| (seconds * 1000.0).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_interval_rounds_to_whole_milliseconds() {
        assert_eq!(interval_ms(0.3754), Some(375));
        assert_eq!(interval_ms(0.3756), Some(376));
        assert_eq!(interval_ms(0.0001), Some(0));
        for invalid in [0.0, -0.25, f64::NAN, f64::INFINITY] {
            assert_eq!(interval_ms(invalid), None);
        }
    }
}
