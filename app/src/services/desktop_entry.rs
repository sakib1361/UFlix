//! Linux menu integration for the AppImage: writes `uflix.desktop` (from `packaging/linux/uflix.desktop`, with `Exec`
//! pointing at this AppImage) and the icon into `$XDG_DATA_HOME`, so UFlix shows in the app menu and the dock with its
//! icon. A file the user (or an AppImage integrator) already has is left alone; only our own file is refreshed when
//! the AppImage moved. Runs once at start-up on a background thread.

use std::path::{Path, PathBuf};

/// The window's app id (Wayland) / WM class (X11); matches the desktop file's name and `StartupWMClass`.
pub const APP_ID: &str = "uflix";

const TEMPLATE: &str = include_str!("../../../packaging/linux/uflix.desktop");
const ICON: &[u8] = include_bytes!("../../ui/uflix.png");
/// Marks a desktop file UFlix wrote, so it may rewrite it.
const MARKER: &str = "X-UFlix-Generated=true";

pub fn ensure() {
    let Some(appimage) = std::env::var_os("APPIMAGE").map(PathBuf::from) else { return };
    std::thread::spawn(move || {
        if let Err(e) = write(&appimage, &engine::paths::data_home()) {
            eprintln!("desktop entry: {e}");
        }
    });
}

fn write(appimage: &Path, data_home: &Path) -> std::io::Result<()> {
    let apps = data_home.join("applications");
    let file = apps.join(format!("{APP_ID}.desktop"));
    let entry = entry(appimage);
    match std::fs::read_to_string(&file) {
        Ok(current) if !current.contains(MARKER) || current == entry => return Ok(()),
        Ok(_) => {} // ours, but for an AppImage at another path
        Err(_) if integrated_elsewhere(&apps, appimage) => return Ok(()),
        Err(_) => {}
    }
    let icon = data_home.join("icons/hicolor/256x256/apps").join(format!("{APP_ID}.png"));
    if !icon.exists() {
        std::fs::create_dir_all(icon.parent().unwrap())?;
        std::fs::write(&icon, ICON)?;
    }
    std::fs::create_dir_all(&apps)?;
    let staged = file.with_extension("desktop.new");
    std::fs::write(&staged, entry)?;
    std::fs::rename(&staged, &file)?;
    // refreshes the MIME cache, so the magnet: handler is known (optional: not every desktop ships it)
    let _ = std::process::Command::new("update-desktop-database")
        .arg(&apps)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    Ok(())
}

/// Another desktop file (appimaged, AppImageLauncher, Gear Lever...) already launches this AppImage.
fn integrated_elsewhere(apps: &Path, appimage: &Path) -> bool {
    let path = appimage.to_string_lossy();
    let Ok(dir) = std::fs::read_dir(apps) else { return false };
    dir.flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "desktop"))
        .any(|e| std::fs::read_to_string(e.path()).is_ok_and(|t| t.lines().any(|l| l.starts_with("Exec=") && l.contains(&*path))))
}

fn entry(appimage: &Path) -> String {
    let path = appimage.to_string_lossy();
    let exec = exec_arg(&path);
    let mut out = String::new();
    for line in TEMPLATE.lines() {
        if let Some(rest) = line.strip_prefix("Exec=") {
            out += &format!("Exec={exec}{}\n", rest.strip_prefix("uflix").unwrap_or(""));
            // TryExec is a plain path (only the string value's escaping), not a quoted argument
            out += &format!("TryExec={}\n", path.replace('\\', "\\\\"));
        } else {
            out += line;
            out.push('\n');
        }
    }
    out += &format!("StartupWMClass={APP_ID}\n{MARKER}\n");
    out
}

/// A path as one quoted `Exec` argument (desktop entry spec: quoting, then the string value's own `\\` escaping).
fn exec_arg(path: &str) -> String {
    let mut quoted = String::from("\"");
    for c in path.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted.replace('\\', "\\\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_line_quotes_the_appimage() {
        let e = entry(Path::new("/home/me/My Apps/UFlix-x86_64.AppImage"));
        assert!(e.contains("Exec=\"/home/me/My Apps/UFlix-x86_64.AppImage\" %U\n"));
        assert!(e.contains("TryExec=/home/me/My Apps/UFlix-x86_64.AppImage\n"));
        assert!(e.contains("StartupWMClass=uflix\n"));
        assert_eq!(exec_arg("/a/$b"), "\"/a/\\\\$b\"");
    }
}
