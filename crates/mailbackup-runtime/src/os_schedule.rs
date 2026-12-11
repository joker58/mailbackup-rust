use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::process::Command;

use mailbackup_core::{CoreError, Result, ScheduleMode, ScheduleSpec};

pub const WINDOWS_TASK: &str = "MailBackup-Rust Backup";
pub const MACOS_LABEL: &str = "ru.mailbackup.rust.backup";
pub const SYSTEMD_UNIT: &str = "mailbackup-rust.service";
pub const SYSTEMD_TIMER: &str = "mailbackup-rust.timer";

/// Installs a per-user system scheduler entry that invokes the CLI. The
/// `run_when_logged_out` mode requires administrator/root rights and returns a
/// clear error instead of silently installing a weaker task.
pub async fn install(spec: &ScheduleSpec, cli_path: &Path) -> Result<String> {
    if !spec.enabled {
        return Err(CoreError::config("Расписание выключено"));
    }
    #[cfg(target_os = "windows")]
    {
        install_windows(spec, cli_path).await
    }
    #[cfg(target_os = "macos")]
    {
        install_macos(spec, cli_path).await
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        install_linux(spec, cli_path).await
    }
}

pub async fn remove() -> Result<String> {
    #[cfg(target_os = "windows")]
    {
        let output = Command::new("schtasks")
            .args(["/Delete", "/TN", WINDOWS_TASK, "/F"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|error| CoreError::Other(format!("schtasks: {error}")))?;
        if output.status.success() {
            Ok("Задание Windows удалено".into())
        } else {
            Err(CoreError::Other(decode_console(&output.stderr)))
        }
    }
    #[cfg(target_os = "macos")]
    {
        let path = macos_plist_path()?;
        let _ = Command::new("launchctl")
            .args(["unload", path.to_string_lossy().as_ref()])
            .output()
            .await;
        let _ = tokio::fs::remove_file(&path).await;
        Ok("LaunchAgent удалён".into())
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let _ = Command::new("systemctl")
            .args(["--user", "disable", "--now", SYSTEMD_TIMER])
            .output()
            .await;
        let dir = systemd_dir()?;
        let _ = tokio::fs::remove_file(dir.join(SYSTEMD_TIMER)).await;
        let _ = tokio::fs::remove_file(dir.join(SYSTEMD_UNIT)).await;
        let _ = Command::new("systemctl")
            .args(["--user", "daemon-reload"])
            .output()
            .await;
        Ok("systemd user timer удалён".into())
    }
}

pub async fn status() -> Result<String> {
    #[cfg(target_os = "windows")]
    {
        let output = Command::new("schtasks")
            .args(["/Query", "/TN", WINDOWS_TASK, "/FO", "LIST"])
            .output()
            .await
            .map_err(|error| CoreError::Other(format!("schtasks: {error}")))?;
        if output.status.success() {
            Ok(decode_console(&output.stdout))
        } else {
            Ok("Задание не установлено".into())
        }
    }
    #[cfg(target_os = "macos")]
    {
        let path = macos_plist_path()?;
        Ok(if path.exists() {
            format!("LaunchAgent: {}", path.display())
        } else {
            "LaunchAgent не установлен".into()
        })
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let output = Command::new("systemctl")
            .args(["--user", "list-timers", SYSTEMD_TIMER, "--no-pager"])
            .output()
            .await
            .map_err(|error| CoreError::Other(format!("systemctl: {error}")))?;
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }
}

#[cfg(target_os = "macos")]
fn cli_args(cli_path: &Path) -> Vec<String> {
    vec![
        cli_path.to_string_lossy().to_string(),
        "backup".into(),
        "--all".into(),
        "--scheduled".into(),
    ]
}

#[cfg(target_os = "windows")]
async fn install_windows(spec: &ScheduleSpec, cli_path: &Path) -> Result<String> {
    let (hour, minute) = parse_time(&spec.time)?;
    let mut args: Vec<String> = vec![
        "/Create".into(),
        "/TN".into(),
        WINDOWS_TASK.into(),
        "/TR".into(),
        format!("\"{}\" backup --all --scheduled", cli_path.display()),
        "/F".into(),
    ];
    match spec.mode {
        ScheduleMode::Daily => {
            args.extend([
                "/SC".into(),
                "DAILY".into(),
                "/ST".into(),
                format!("{hour:02}:{minute:02}"),
            ]);
        }
        ScheduleMode::Weekly => {
            let days = if spec.weekdays.is_empty() {
                "MON,TUE,WED,THU,FRI,SAT,SUN".to_string()
            } else {
                spec.weekdays
                    .iter()
                    .map(|day| weekday_name(*day))
                    .collect::<Vec<_>>()
                    .join(",")
            };
            args.extend([
                "/SC".into(),
                "WEEKLY".into(),
                "/D".into(),
                days,
                "/ST".into(),
                format!("{hour:02}:{minute:02}"),
            ]);
        }
        ScheduleMode::Monthly => {
            args.extend([
                "/SC".into(),
                "MONTHLY".into(),
                "/D".into(),
                spec.day_of_month.to_string(),
                "/ST".into(),
                format!("{hour:02}:{minute:02}"),
            ]);
        }
        ScheduleMode::EveryHours => {
            args.extend([
                "/SC".into(),
                "HOURLY".into(),
                "/MO".into(),
                spec.every_hours.clamp(1, 23).to_string(),
            ]);
        }
    }
    if spec.run_when_logged_out {
        // Running as SYSTEM requires an elevated shell. We do not silently
        // fall back: the user explicitly asked for this mode.
        args.extend(["/RU".into(), "SYSTEM".into()]);
    }
    let output = Command::new("schtasks")
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|error| CoreError::Other(format!("schtasks: {error}")))?;
    if output.status.success() {
        Ok(decode_console(&output.stdout))
    } else {
        let stderr = decode_console(&output.stderr);
        if spec.run_when_logged_out {
            Err(CoreError::Other(format!(
                "Не удалось создать задание от имени SYSTEM (нужны права администратора). \
                 Запустите приложение от имени администратора или отключите режим «без входа \
                 пользователя». Ответ планировщика: {stderr}"
            )))
        } else {
            Err(CoreError::Other(format!("schtasks: {stderr}")))
        }
    }
}

#[cfg(target_os = "macos")]
fn macos_plist_path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").ok_or_else(|| CoreError::config("Не задан HOME"))?;
    Ok(PathBuf::from(home)
        .join("Library/LaunchAgents")
        .join(format!("{MACOS_LABEL}.plist")))
}

#[cfg(target_os = "macos")]
async fn install_macos(spec: &ScheduleSpec, cli_path: &Path) -> Result<String> {
    if spec.run_when_logged_out {
        return Err(CoreError::Other(
            "На macOS запуск без входа пользователя возможен только через LaunchDaemon, для \
             которого нужны права root. Установите LaunchDaemon вручную или отключите этот режим."
                .into(),
        ));
    }
    let (hour, minute) = parse_time(&spec.time)?;
    let schedule_xml = match spec.mode {
        ScheduleMode::Daily => format!(
            "<key>StartCalendarInterval</key><dict><key>Hour</key><integer>{hour}</integer><key>Minute</key><integer>{minute}</integer></dict>"
        ),
        ScheduleMode::Weekly => {
            let days = if spec.weekdays.is_empty() {
                vec![1, 2, 3, 4, 5, 6, 7]
            } else {
                spec.weekdays.clone()
            };
            let entries: Vec<String> = days
                .iter()
                .map(|day| {
                    format!(
                        "<dict><key>Weekday</key><integer>{}</integer><key>Hour</key><integer>{hour}</integer><key>Minute</key><integer>{minute}</integer></dict>",
                        day % 7
                    )
                })
                .collect();
            format!(
                "<key>StartCalendarInterval</key><array>{}</array>",
                entries.join("")
            )
        }
        ScheduleMode::Monthly => format!(
            "<key>StartCalendarInterval</key><dict><key>Day</key><integer>{}</integer><key>Hour</key><integer>{hour}</integer><key>Minute</key><integer>{minute}</integer></dict>",
            spec.day_of_month
        ),
        ScheduleMode::EveryHours => format!(
            "<key>StartInterval</key><integer>{}</integer>",
            spec.every_hours.clamp(1, 168) * 3600
        ),
    };
    let args = cli_args(cli_path)
        .iter()
        .map(|arg| format!("<string>{}</string>", escape_xml(arg)))
        .collect::<Vec<_>>()
        .join("");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{MACOS_LABEL}</string>
<key>ProgramArguments</key><array>{args}</array>
{schedule_xml}
<key>RunAtLoad</key><false/>
</dict></plist>"#
    );
    let path = macos_plist_path()?;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&path, plist).await?;
    let output = Command::new("launchctl")
        .args(["load", path.to_string_lossy().as_ref()])
        .output()
        .await
        .map_err(|error| CoreError::Other(format!("launchctl: {error}")))?;
    if output.status.success() {
        Ok(format!("LaunchAgent установлен: {}", path.display()))
    } else {
        Err(CoreError::Other(
            String::from_utf8_lossy(&output.stderr).to_string(),
        ))
    }
}

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
fn systemd_dir() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").ok_or_else(|| CoreError::config("Не задан HOME"))?;
    Ok(PathBuf::from(home).join(".config/systemd/user"))
}

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
async fn install_linux(spec: &ScheduleSpec, cli_path: &Path) -> Result<String> {
    if spec.run_when_logged_out {
        let output = Command::new("loginctl")
            .args(["enable-linger", &whoami()])
            .output()
            .await;
        match output {
            Ok(output) if output.status.success() => {}
            _ => {
                return Err(CoreError::Other(
                    "Для запуска без входа пользователя нужен `loginctl enable-linger` \
                     (требуются права администратора)."
                        .into(),
                ))
            }
        }
    }
    let dir = systemd_dir()?;
    tokio::fs::create_dir_all(&dir).await?;
    let unit = format!(
        "[Unit]\nDescription=MailBackup-Rust scheduled backup\n\n[Service]\nType=oneshot\nExecStart=\"{}\" backup --all --scheduled\n",
        cli_path.display()
    );
    let calendar = match spec.mode {
        ScheduleMode::Daily => {
            let (hour, minute) = parse_time(&spec.time)?;
            format!("*-*-* {hour:02}:{minute:02}:00")
        }
        ScheduleMode::Weekly => {
            let (hour, minute) = parse_time(&spec.time)?;
            let days = if spec.weekdays.is_empty() {
                "Mon,Tue,Wed,Thu,Fri,Sat,Sun".to_string()
            } else {
                spec.weekdays
                    .iter()
                    .map(|day| weekday_short(*day))
                    .collect::<Vec<_>>()
                    .join(",")
            };
            format!("{days} *-*-* {hour:02}:{minute:02}:00")
        }
        ScheduleMode::Monthly => {
            let (hour, minute) = parse_time(&spec.time)?;
            format!("*-*-{:02} {hour:02}:{minute:02}:00", spec.day_of_month)
        }
        ScheduleMode::EveryHours => {
            format!("*-*-* 00/{}:00:00", spec.every_hours.clamp(1, 23))
        }
    };
    let timer = format!(
        "[Unit]\nDescription=MailBackup-Rust schedule\n\n[Timer]\nOnCalendar={calendar}\nPersistent=true\nRandomizedDelaySec=120\n\n[Install]\nWantedBy=timers.target\n"
    );
    tokio::fs::write(dir.join(SYSTEMD_UNIT), unit).await?;
    tokio::fs::write(dir.join(SYSTEMD_TIMER), timer).await?;
    let output = Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .output()
        .await
        .map_err(|error| CoreError::Other(format!("systemctl: {error}")))?;
    if !output.status.success() {
        return Err(CoreError::Other(
            String::from_utf8_lossy(&output.stderr).to_string(),
        ));
    }
    let output = Command::new("systemctl")
        .args(["--user", "enable", "--now", SYSTEMD_TIMER])
        .output()
        .await
        .map_err(|error| CoreError::Other(format!("systemctl: {error}")))?;
    if output.status.success() {
        Ok("systemd user timer установлен".into())
    } else {
        Err(CoreError::Other(
            String::from_utf8_lossy(&output.stderr).to_string(),
        ))
    }
}

/// Windows scheduler tools write console output in the active OEM code page
/// (CP866 on Russian Windows), not UTF-8. Decoding it as UTF-8 is what produced
/// the `�����` strings in the schedule status block.
fn decode_console(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    #[cfg(target_os = "windows")]
    {
        let (text, _, _) = encoding_rs::IBM866.decode(bytes);
        return text.into_owned();
    }
    #[cfg(not(target_os = "windows"))]
    {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn parse_time(value: &str) -> Result<(u32, u32)> {
    let (hour, minute) = value
        .trim()
        .split_once(':')
        .ok_or_else(|| CoreError::config("Время расписания должно быть в формате HH:MM"))?;
    let hour: u32 = hour
        .parse()
        .map_err(|_| CoreError::config("Некорректный час в расписании"))?;
    let minute: u32 = minute
        .parse()
        .map_err(|_| CoreError::config("Некорректная минута в расписании"))?;
    if hour > 23 || minute > 59 {
        return Err(CoreError::config(
            "Время расписания вне допустимого диапазона",
        ));
    }
    Ok((hour, minute))
}

fn weekday_name(day: u8) -> String {
    ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"]
        .get(day.saturating_sub(1) as usize)
        .unwrap_or(&"MON")
        .to_string()
}

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
fn weekday_short(day: u8) -> &'static str {
    ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        .get(day.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("Mon")
}

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
fn whoami() -> String {
    std::env::var("USER").unwrap_or_else(|_| {
        std::process::Command::new("id")
            .arg("-un")
            .output()
            .ok()
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .unwrap_or_default()
    })
}

#[cfg(target_os = "macos")]
fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Finds the CLI next to the GUI executable or on PATH.
pub fn find_cli() -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        "mailbackup-cli.exe"
    } else {
        "mailbackup-cli"
    };
    if let Ok(current) = std::env::current_exe() {
        if let Some(parent) = current.parent() {
            let candidate = parent.join(exe_name);
            if candidate.exists() {
                return Some(candidate);
            }
            // Tauri keeps the target-triple suffix on external binaries in
            // some development/bundling modes.
            if let Ok(entries) = std::fs::read_dir(parent) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    let valid_name = if cfg!(windows) {
                        name.ends_with(".exe")
                    } else {
                        !name.contains('.')
                    };
                    if name.starts_with("mailbackup-cli-") && valid_name {
                        return Some(entry.path());
                    }
                }
            }
        }
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join(exe_name))
            .find(|candidate| candidate.exists())
    })
}

/// Next scheduled tick used by the in-app scheduler.
pub fn next_tick(
    spec: &ScheduleSpec,
    now: chrono::DateTime<chrono::Local>,
) -> Option<chrono::DateTime<chrono::Local>> {
    mailbackup_core::schedule::next_occurrence(spec, now)
}

/// Human-readable platform scheduler name.
pub fn platform_name() -> &'static str {
    if cfg!(windows) {
        "Task Scheduler"
    } else if cfg!(target_os = "macos") {
        "launchd"
    } else {
        "systemd user timer"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "windows")]
    #[test]
    fn decodes_russian_oem_console_output() {
        let source = "Задание не установлено";
        let (bytes, _, _) = encoding_rs::IBM866.encode(source);
        assert_eq!(decode_console(bytes.as_ref()), source);
    }

    #[tokio::test]
    async fn status_does_not_contain_replacement_characters() {
        if let Ok(text) = status().await {
            assert!(!text.contains('\u{FFFD}'), "raw scheduler output: {text}");
        }
    }
}
