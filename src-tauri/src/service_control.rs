use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use tauri::State;

use crate::state::DesktopState;

const SERVICE_NAME: &str = "MailBackupService";
const VIRTUAL_ACCOUNT: &str = "NT SERVICE\\MailBackupService";
/// GUI applications must not pop up a console window for helper processes.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceStatus {
    pub installed: bool,
    pub running: bool,
    pub state: String,
    pub account: Option<String>,
    pub binary_path: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceOperation {
    pub status: ServiceStatus,
    pub message: String,
}

fn output(command: &mut Command) -> Result<String, String> {
    let result = command.output().map_err(|error| {
        format!(
            "Не удалось запустить {}: {error}",
            command.get_program().to_string_lossy()
        )
    })?;
    let text = decode_console(&result.stdout) + &decode_console(&result.stderr);
    if result.status.success() {
        Ok(text)
    } else {
        Err(text.trim().to_string())
    }
}

fn decode_console(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    #[cfg(windows)]
    {
        let (text, _, _) = encoding_rs::IBM866.decode(bytes);
        return text.into_owned();
    }
    #[cfg(not(windows))]
    {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// `icacls` does not resolve the cmd-style `.\user` alias. Convert it to the
/// real local `COMPUTERNAME\user` form; leave domain and well-known accounts.
fn normalize_account(account: &str) -> String {
    let account = account.trim();
    let computer = std::env::var("COMPUTERNAME").unwrap_or_default();
    if let Some(user) = account.strip_prefix(".\\") {
        if computer.is_empty() {
            return user.to_string();
        }
        return format!("{computer}\\{user}");
    }
    if !account.contains('\\')
        && !account.starts_with("NT AUTHORITY\\")
        && !account.starts_with("NT SERVICE\\")
    {
        if computer.is_empty() {
            return account.to_string();
        }
        return format!("{computer}\\{account}");
    }
    account.to_string()
}

fn sc(args: &[&str]) -> Result<String, String> {
    let mut command = command("sc.exe");
    command.args(args);
    output(&mut command)
}

fn is_elevated_process() -> bool {
    command("net.exe")
        .args(["session"])
        .output()
        .map(|result| result.status.success())
        .unwrap_or(false)
}

fn service_exe() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "mailbackup-service.exe"
    } else {
        "mailbackup-service"
    };
    let mut candidates = Vec::new();
    if let Ok(current) = std::env::current_exe() {
        if let Some(parent) = current.parent() {
            candidates.push(parent.join(name));
            if let Ok(entries) = std::fs::read_dir(parent) {
                for entry in entries.flatten() {
                    let file_name = entry.file_name().to_string_lossy().to_string();
                    if file_name.starts_with("mailbackup-service-") && file_name.ends_with(".exe") {
                        candidates.push(entry.path());
                    }
                }
            }
        }
    }
    candidates.push(PathBuf::from("target/release").join(name));
    candidates.push(PathBuf::from("src-tauri/binaries").join(name));
    candidates.into_iter().find(|path| path.exists())
}

fn state_from_query(text: &str) -> String {
    // `sc.exe` localizes field names on some Windows languages. State names
    // (RUNNING/STOPPED) remain stable, so locate the state token directly.
    const STATES: [&str; 7] = [
        "RUNNING",
        "STOPPED",
        "START_PENDING",
        "STOP_PENDING",
        "CONTINUE_PENDING",
        "PAUSE_PENDING",
        "PAUSED",
    ];
    for token in text.split_whitespace() {
        let token = token.trim_matches(|c: char| c == ',' || c == ';');
        if STATES.contains(&token) {
            return token.to_string();
        }
    }
    // Fallback for systems where even the state word is localized:
    // STATE : 4 RUNNING (1 stopped, 2 start pending, 3 stop pending,
    // 4 running, 5 continue pending, 6 pause pending, 7 paused).
    for line in text.lines() {
        let Some((_, value)) = line.split_once(':') else {
            continue;
        };
        let Some(code) = value
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<u32>().ok())
        else {
            continue;
        };
        if let Some(state) = match code {
            1 => Some("STOPPED"),
            2 => Some("START_PENDING"),
            3 => Some("STOP_PENDING"),
            4 => Some("RUNNING"),
            5 => Some("CONTINUE_PENDING"),
            6 => Some("PAUSE_PENDING"),
            7 => Some("PAUSED"),
            _ => None,
        } {
            return state.to_string();
        }
    }
    "UNKNOWN".to_string()
}

fn query_state() -> Option<String> {
    sc(&["query", SERVICE_NAME])
        .ok()
        .map(|text| state_from_query(&text))
}

/// SCM reports STOP_PENDING/START_PENDING for a while. Poll until the requested
/// terminal state is reached so the GUI never shows a stale RUNNING badge.
fn wait_for_state(target: &str, timeout: std::time::Duration) -> Result<String, String> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let state = query_state().unwrap_or_else(|| "STOPPED".into());
        if state == target {
            return Ok(state);
        }
        if std::time::Instant::now() >= deadline {
            return Ok(state);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

fn status() -> ServiceStatus {
    match sc(&["query", SERVICE_NAME]) {
        Ok(text) => {
            let state = state_from_query(&text);
            let running = state == "RUNNING";
            let config = sc(&["qc", SERVICE_NAME]).unwrap_or_default();
            let account = config
                .lines()
                .find(|line| line.contains("SERVICE_START_NAME"))
                .and_then(|line| line.split(':').nth(1))
                .map(|value| value.trim().to_string());
            let binary_path = config
                .lines()
                .find(|line| line.contains("BINARY_PATH_NAME"))
                .and_then(|line| line.split(':').nth(1))
                .map(|value| value.trim().to_string());
            ServiceStatus {
                installed: true,
                running,
                state,
                account,
                binary_path,
                error: None,
            }
        }
        Err(error) => ServiceStatus {
            installed: false,
            running: false,
            state: "NOT_INSTALLED".into(),
            account: None,
            binary_path: None,
            error: Some(error),
        },
    }
}

fn ensure_event_source() {
    let mut command = command("reg.exe");
    command.args([
        "add",
        r"HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application\MailBackupService",
        "/v",
        "EventMessageFile",
        "/t",
        "REG_EXPAND_SZ",
        "/d",
        r"%SystemRoot%\System32\EventCreate.exe",
        "/f",
    ]);
    let _ = output(&mut command);
}

fn grant(path: &Path, account: &str) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let grant = format!("{account}:(OI)(CI)F");
    let mut command = command("icacls.exe");
    command
        .arg(path)
        .arg("/grant")
        .arg(grant)
        .arg("/Q")
        .arg("/C");
    output(&mut command).map(|_| ()).map_err(|error| {
        format!(
            "Не удалось выдать права на {} для {}: {error}",
            path.display(),
            account
        )
    })
}

#[tauri::command]
pub async fn service_status() -> Result<ServiceStatus, String> {
    Ok(status())
}

#[tauri::command]
pub async fn is_elevated() -> bool {
    is_elevated_process()
}

/// UAC helper: restart the GUI elevated so the user does not have to find
/// "Run as administrator" manually.
#[tauri::command]
pub async fn restart_elevated(app: tauri::AppHandle) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let quoted = exe.display().to_string().replace('\'', "''");
    let script = format!("Start-Process -FilePath '{quoted}' -Verb RunAs");
    let mut command = command("powershell.exe");
    command.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script]);
    output(&mut command)?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn service_install(
    state: State<'_, DesktopState>,
    account: String,
    password: String,
    data_dir: String,
    archive_dir: String,
    virtual_account: bool,
) -> Result<ServiceOperation, String> {
    if !is_elevated_process() {
        return Err("Установка службы требует прав администратора. Запустите MailBackup-Rust от имени администратора.".into());
    }
    let exe = service_exe().ok_or_else(|| {
        "Не найден mailbackup-service.exe рядом с приложением. Установите полную сборку 0.3.0+."
            .to_string()
    })?;
    let data_dir = PathBuf::from(data_dir.trim());
    let archive_dir = PathBuf::from(archive_dir.trim());
    let account = if virtual_account {
        VIRTUAL_ACCOUNT.to_string()
    } else {
        normalize_account(&account)
    };
    if data_dir.as_os_str().is_empty() || archive_dir.as_os_str().is_empty() {
        return Err("Укажите каталог данных и каталог архива".into());
    }
    if account.is_empty() || (!virtual_account && password.is_empty()) {
        return Err("Укажите учётную запись службы и пароль".into());
    }
    if !data_dir.join("mailbackup.db").exists() {
        return Err(format!(
            "В каталоге данных {} нет mailbackup.db. Укажите существующий каталог данных приложения.",
            data_dir.display()
        ));
    }
    let _ = state;
    let bin_path = format!(
        "\"{}\" --data-dir \"{}\"",
        exe.display(),
        data_dir.display()
    );
    let existing = status().installed;
    if existing {
        let _ = sc(&["stop", SERVICE_NAME]);
        sc(&["config", SERVICE_NAME, "binPath=", &bin_path])?;
        if virtual_account {
            sc(&["config", SERVICE_NAME, "obj=", VIRTUAL_ACCOUNT])?;
        } else {
            sc(&[
                "config",
                SERVICE_NAME,
                "obj=",
                &account,
                "password=",
                &password,
            ])?;
        }
        sc(&["config", SERVICE_NAME, "start=", "delayed-auto"])?;
    } else {
        // A virtual account is only resolvable after the service exists. Create
        // the service as LocalSystem, then switch it to the VSA; for a normal
        // account we can use the credentials directly.
        if virtual_account {
            sc(&[
                "create",
                SERVICE_NAME,
                "binPath=",
                &bin_path,
                "start=",
                "delayed-auto",
                "DisplayName=",
                "MailBackup-Rust Backup Service",
            ])?;
            sc(&["config", SERVICE_NAME, "obj=", VIRTUAL_ACCOUNT])?;
        } else {
            sc(&[
                "create",
                SERVICE_NAME,
                "binPath=",
                &bin_path,
                "obj=",
                &account,
                "password=",
                &password,
                "start=",
                "delayed-auto",
                "DisplayName=",
                "MailBackup-Rust Backup Service",
            ])?;
        }
        let _ = sc(&[
            "description",
            SERVICE_NAME,
            "Headless MailBackup-Rust scheduler and backup service",
        ]);
        let _ = sc(&[
            "failure",
            SERVICE_NAME,
            "reset=",
            "86400",
            "actions=",
            "restart/60000/restart/60000/restart/60000",
        ]);
    }
    // The VSA SID exists only after the service has been created. Grant ACLs
    // after SCM registration for both modes.
    grant(&data_dir, &account)?;
    grant(&archive_dir, &account)?;
    ensure_event_source();
    sc(&["start", SERVICE_NAME])?;
    wait_for_state("RUNNING", std::time::Duration::from_secs(30))?;
    let message = if existing {
        "Служба обновлена и запущена"
    } else {
        "Служба установлена и запущена"
    };
    Ok(ServiceOperation {
        status: status(),
        message: message.into(),
    })
}

#[tauri::command]
pub async fn service_control(action: String) -> Result<ServiceOperation, String> {
    if !is_elevated_process() {
        return Err("Управление службой требует прав администратора".into());
    }
    let message = match action.as_str() {
        "start" => {
            sc(&["start", SERVICE_NAME])?;
            wait_for_state("RUNNING", std::time::Duration::from_secs(30))?;
            "Служба запущена"
        }
        "stop" => {
            sc(&["stop", SERVICE_NAME])?;
            wait_for_state("STOPPED", std::time::Duration::from_secs(30))?;
            "Служба остановлена"
        }
        "restart" => {
            let _ = sc(&["stop", SERVICE_NAME]);
            wait_for_state("STOPPED", std::time::Duration::from_secs(30))?;
            sc(&["start", SERVICE_NAME])?;
            wait_for_state("RUNNING", std::time::Duration::from_secs(30))?;
            "Служба перезапущена"
        }
        _ => return Err(format!("Неизвестное действие: {action}")),
    };
    Ok(ServiceOperation {
        status: status(),
        message: message.into(),
    })
}

#[tauri::command]
pub async fn service_uninstall() -> Result<ServiceOperation, String> {
    if !is_elevated_process() {
        return Err("Удаление службы требует прав администратора".into());
    }
    let _ = sc(&["stop", SERVICE_NAME]);
    wait_for_state("STOPPED", std::time::Duration::from_secs(30))?;
    sc(&["delete", SERVICE_NAME])?;
    Ok(ServiceOperation {
        status: status(),
        message: "Служба удалена; данные и архив оставлены на диске".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_running_even_when_sc_field_is_localized() {
        let text = "SERVICE_NAME: MailBackupService\r\n        STATE              : 4  RUNNING\r\n";
        assert_eq!(state_from_query(text), "RUNNING");
        let localized =
            "ИМЯ_СЛУЖБЫ: MailBackupService\r\n        СОСТОЯНИЕ          : 4  RUNNING\r\n";
        assert_eq!(state_from_query(localized), "RUNNING");
    }
}
