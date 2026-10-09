//! Windows integrations are opt-in. Merely opening the app does not write the Run key.
pub fn startup_command(path: &std::path::Path) -> Result<String, String> {
    let path = path.to_str().ok_or("The app path is not valid Unicode")?;
    if path.contains(['"', '\r', '\n']) || !path.to_lowercase().ends_with(".exe") {
        return Err("Invalid startup executable path".into());
    }
    Ok(format!("\"{path}\""))
}

pub fn media_action(code: &str, pressed: bool) -> Option<&'static str> {
    if !pressed {
        return None;
    }
    match code {
        "MediaPlayPause" => Some("toggle"),
        "MediaTrackNext" => Some("next"),
        "MediaTrackPrevious" => Some("previous"),
        _ => None,
    }
}

#[cfg(all(windows, feature = "desktop"))]
mod registry {
    use windows_sys::Win32::System::Registry::*;
    const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }
    pub fn read() -> Result<Option<String>, String> {
        let mut buffer = vec![0u16; 4096];
        let mut bytes = (buffer.len() * 2) as u32;
        let result = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(RUN).as_ptr(),
                wide("Spotifolder").as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if result == 2 {
            return Ok(None);
        }
        if result != 0 {
            return Err("Cannot read Start with Windows preference".into());
        }
        let n = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
        Ok(Some(String::from_utf16_lossy(&buffer[..n])))
    }
    pub fn write(enabled: bool) -> Result<(), String> {
        let command = super::startup_command(
            &std::env::current_exe().map_err(|_| "Cannot find app executable")?,
        )?;
        let mut key = std::ptr::null_mut();
        let opened = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide(RUN).as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut key,
            )
        };
        if opened != 0 {
            return Err("Cannot open your Windows startup settings".into());
        }
        let result = unsafe {
            if enabled {
                let data = wide(&command);
                RegSetValueExW(
                    key,
                    wide("Spotifolder").as_ptr(),
                    0,
                    REG_SZ,
                    data.as_ptr().cast(),
                    (data.len() * 2) as u32,
                )
            } else {
                RegDeleteValueW(key, wide("Spotifolder").as_ptr())
            }
        };
        unsafe {
            RegCloseKey(key);
        }
        if result == 0 || !enabled && result == 2 {
            Ok(())
        } else {
            Err("Cannot update Start with Windows preference".into())
        }
    }
}
#[cfg(all(windows, feature = "desktop"))]
pub use registry::{read as startup_value, write as set_startup};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_quotes_spaces_and_rejects_extra_commands() {
        assert_eq!(
            startup_command(std::path::Path::new("C:\\My App\\spotifolder.exe")).unwrap(),
            "\"C:\\My App\\spotifolder.exe\""
        );
        assert!(startup_command(std::path::Path::new("C:\\app.exe\" -extra.exe")).is_err());
        assert!(startup_command(std::path::Path::new("C:\\app.exe\nother.exe")).is_err());
    }
    #[test]
    fn media_keys_fire_only_on_press_and_ignore_other_keys() {
        assert_eq!(media_action("MediaPlayPause", true), Some("toggle"));
        assert_eq!(media_action("MediaTrackNext", true), Some("next"));
        assert_eq!(media_action("MediaTrackPrevious", true), Some("previous"));
        assert_eq!(media_action("MediaPlayPause", false), None);
        assert_eq!(media_action("KeyP", true), None);
    }
}
