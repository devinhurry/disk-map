use std::path::Path;
use std::process::Command;

/// Reveal an existing file or folder in macOS Finder.
pub fn reveal_in_finder(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("路径不存在: {}", path.display()));
    }
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("open")
            .arg("-R")
            .arg(path)
            .status()
            .map_err(|e| format!("无法打开访达: {}", e))?;
        if !status.success() {
            return Err("访达返回错误状态".to_string());
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("仅 macOS 支持在访达中显示".to_string())
    }
}

/// Move a file or directory to the macOS Trash (recoverable, never permanent rm -rf).
pub fn move_to_trash(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("目标不存在: {}", path.display()));
    }
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = canonical.display().to_string();
    // Guard against accidentally trashing system roots or home directory itself.
    let home = std::env::var("HOME").unwrap_or_default();
    if s == "/"
        || s == "/System"
        || s == "/System/Volumes/Data"
        || s == "/Users"
        || s == "/Applications"
        || s == "/Library"
        || (!home.is_empty() && s == home)
    {
        return Err(format!("安全保护：禁止将系统目录或主目录移到废纸篓 ({})", s));
    }

    trash::delete(&canonical).map_err(|e| format!("移到废纸篓失败: {}", e))
}

/// Open macOS System Settings -> Privacy & Security -> Full Disk Access.
pub fn open_full_disk_access_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
            .status()
            .map_err(|e| format!("无法打开系统设置: {}", e))?;
        if !status.success() {
            return Err("无法打开完全磁盘访问权限设置".to_string());
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("仅 macOS 支持此设置".to_string())
    }
}
