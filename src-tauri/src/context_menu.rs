const SHELL_KEY: &str = r"Software\Classes\Directory\shell\LidPush.Scan";
const BACKGROUND_SHELL_KEY: &str =
    r"Software\Classes\Directory\Background\shell\LidPush.Scan";
const MENU_LABEL: &str = "LidPush — Scan this project";

const FILE_SHELL_KEY: &str = r"Software\Classes\*\shell\LidPush.Scan";

fn shell_keys() -> [&'static str; 3] {
    [SHELL_KEY, BACKGROUND_SHELL_KEY, FILE_SHELL_KEY]
}

fn normalized_exe_path(exe: &std::path::Path) -> String {
    let raw = exe.to_string_lossy();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

fn quoted_exe_path(exe: &std::path::Path) -> String {
    format!("\"{}\"", normalized_exe_path(exe))
}

fn icon_value(exe: &std::path::Path) -> String {
    format!("{},0", normalized_exe_path(exe))
}

fn command_line(exe: &std::path::Path) -> String {
    // Explorer expands %V at invocation time. Pass it as a quoted CLI argument
    // so reserved URL characters cannot corrupt the folder path.
    format!("{} --scan-path \"%V\"", quoted_exe_path(exe))
}

#[cfg(windows)]
fn register_keys() -> Result<(), String> {
    use windows_registry::CURRENT_USER;

    let exe = std::env::current_exe().map_err(|e| format!("Cannot locate executable: {}", e))?;
    let command = command_line(&exe);
    let icon = icon_value(&exe);

    for key_path in shell_keys() {
        let key = CURRENT_USER
            .create(key_path)
            .map_err(|e| format!("Cannot register context menu: {}", e))?;
        key.set_string("", MENU_LABEL)
            .map_err(|e| format!("Cannot set context menu label: {}", e))?;
        key.set_string("Icon", &icon)
            .map_err(|e| format!("Cannot set context menu icon: {}", e))?;
        key.set_string("Position", "Top")
            .map_err(|e| format!("Cannot set context menu position: {}", e))?;

        let command_path = format!(r"{}\command", key_path);
        let command_key = CURRENT_USER
            .create(command_path)
            .map_err(|e| format!("Cannot register context menu command: {}", e))?;
        command_key
            .set_string("", &command)
            .map_err(|e| format!("Cannot set context menu command: {}", e))?;
    }

    Ok(())
}

#[cfg(not(windows))]
fn register_keys() -> Result<(), String> {
    Ok(())
}

pub fn register_context_menu_at_startup() {
    let _ = register_keys();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn command_line_quotes_path_and_percent_v() {
        let exe = Path::new(r"C:\Program Files\LidPush\LidPush.exe");
        assert_eq!(
            command_line(exe),
            "\"C:\\Program Files\\LidPush\\LidPush.exe\" --scan-path \"%V\""
        );
    }

    #[test]
    fn command_line_strips_verbatim_prefix() {
        let exe = Path::new(r"\\?\C:\Users\dev\LidPush.exe");
        assert_eq!(
            command_line(exe),
            "\"C:\\Users\\dev\\LidPush.exe\" --scan-path \"%V\""
        );
    }

    #[test]
    fn icon_value_formats_exe_and_resource_index() {
        let exe = Path::new(r"C:\Program Files\LidPush\LidPush.exe");
        assert_eq!(
            icon_value(exe),
            r"C:\Program Files\LidPush\LidPush.exe,0"
        );
    }

    #[test]
    fn icon_value_strips_verbatim_prefix() {
        let exe = Path::new(r"\\?\C:\Users\dev\LidPush.exe");
        assert_eq!(icon_value(exe), r"C:\Users\dev\LidPush.exe,0");
    }
}
