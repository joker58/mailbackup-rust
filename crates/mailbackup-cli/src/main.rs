use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use tokio::time::{sleep, Instant};

use mailbackup_core::{
    AccountDraft, DataKind, Provider, RunStatus, RunTrigger, ScheduleMode, ScheduleSpec,
    SecretKind, SecretPresence, Settings,
};
use mailbackup_runtime::{AppPaths, AppService, ServiceEvent};

#[derive(Parser, Debug)]
#[command(
    name = "mailbackup-cli",
    version,
    about = "MailBackup-Rust: резервное копирование почты, файлов, контактов и календаря",
    long_about = None
)]
struct Cli {
    /// Переопределить каталог данных (настройки, SQLite, логи).
    #[arg(long, global = true, env = "MAILBACKUP_DATA_DIR")]
    data_dir: Option<PathBuf>,

    /// JSON-вывод для интеграции со скриптами.
    #[arg(long, global = true)]
    json: bool,

    /// Уровень логирования (error, warn, info, debug, trace).
    #[arg(long, global = true, default_value = "info")]
    log_level: String,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Запустить резервное копирование.
    Backup(BackupArgs),
    /// Восстановить данные из архива.
    Restore(RestoreArgs),
    /// Проверить целостность архива.
    Verify(VerifyArgs),
    /// Управление ящиками.
    Accounts {
        #[command(subcommand)]
        command: AccountsCommand,
    },
    /// Системное расписание (Task Scheduler / launchd / systemd).
    Schedule {
        #[command(subcommand)]
        command: ScheduleCommand,
    },
    /// История запусков.
    Runs {
        #[command(subcommand)]
        command: RunsCommand,
    },
    /// Настройки приложения.
    Settings {
        #[command(subcommand)]
        command: SettingsCommand,
    },
}

#[derive(Args, Debug)]
struct BackupArgs {
    /// Копировать все включённые ящики.
    #[arg(long, conflicts_with = "account")]
    all: bool,
    /// Адрес ящика (можно несколько раз).
    #[arg(long = "account")]
    account: Vec<String>,
    /// Внутренний флаг для системного планировщика.
    #[arg(long, hide = true)]
    scheduled: bool,
    /// Сбросить курсоры и скачать всё заново.
    #[arg(long)]
    full: bool,
}

#[derive(Args, Debug)]
struct RestoreArgs {
    /// Ящик-источник.
    #[arg(long)]
    account: Option<String>,
    /// ID снимка (по умолчанию — текущее состояние архива).
    #[arg(long)]
    snapshot: Option<String>,
    /// Целевой адрес (по умолчанию совпадает с источником).
    #[arg(long)]
    to: Option<String>,
    /// Пакетный режим: CSV source_email;target_email;пароли…
    #[arg(long)]
    batch: Option<PathBuf>,
    /// Пароли целевого ящика. Если не заданы и цель = источник, берутся из keyring.
    #[arg(long, env = "MAILBACKUP_MAIL_PASSWORD")]
    mail_password: Option<String>,
    #[arg(long, env = "MAILBACKUP_FILES_PASSWORD")]
    files_password: Option<String>,
    #[arg(long, env = "MAILBACKUP_CONTACTS_PASSWORD")]
    contacts_password: Option<String>,
    #[arg(long, env = "MAILBACKUP_CALENDAR_PASSWORD")]
    calendar_password: Option<String>,
    #[arg(long)]
    imap_host: Option<String>,
    #[arg(long)]
    imap_port: Option<u16>,
    #[arg(long)]
    webdav_url: Option<String>,
    #[arg(long)]
    caldav_url: Option<String>,
    #[arg(long)]
    carddav_url: Option<String>,
}

#[derive(Args, Debug)]
struct VerifyArgs {
    #[arg(long, conflicts_with = "account")]
    all: bool,
    #[arg(long = "account")]
    account: Vec<String>,
    /// Проверять также файлы Яндекс.Диска.
    #[arg(long)]
    include_files: bool,
    /// Пометить найденные повреждённые элементы для повторной загрузки.
    #[arg(long)]
    redownload: bool,
}

#[derive(Subcommand, Debug)]
enum AccountsCommand {
    /// Список ящиков и статусов.
    List,
    /// Добавить ящик.
    Add(AddArgs),
    /// Удалить ящик из приложения (архив остаётся, если не указан --delete-archive).
    Remove {
        #[arg(long)]
        email: String,
        #[arg(long)]
        delete_archive: bool,
    },
    /// Импорт CSV/TSV со списком ящиков.
    Import { file: PathBuf },
    /// Напечатать шаблон файла импорта.
    Template,
    /// Проверить подключение.
    Test {
        #[arg(long)]
        email: String,
    },
    /// Задать или удалить пароль приложения.
    SetPassword {
        #[arg(long)]
        email: String,
        #[arg(long, value_parser = parse_secret_kind)]
        kind: SecretKind,
        #[arg(long)]
        password: Option<String>,
    },
}

#[derive(Args, Debug)]
struct AddArgs {
    #[arg(long)]
    email: String,
    #[arg(long, default_value = "auto")]
    provider: String,
    #[arg(long)]
    display_name: Option<String>,
    #[arg(long)]
    imap_host: Option<String>,
    #[arg(long, default_value_t = 993)]
    imap_port: u16,
    #[arg(long)]
    webdav_url: Option<String>,
    #[arg(long)]
    caldav_url: Option<String>,
    #[arg(long)]
    carddav_url: Option<String>,
    #[arg(long, env = "MAILBACKUP_MAIL_PASSWORD")]
    mail_password: Option<String>,
    #[arg(long, env = "MAILBACKUP_FILES_PASSWORD")]
    files_password: Option<String>,
    #[arg(long, env = "MAILBACKUP_CONTACTS_PASSWORD")]
    contacts_password: Option<String>,
    #[arg(long, env = "MAILBACKUP_CALENDAR_PASSWORD")]
    calendar_password: Option<String>,
}

#[derive(Subcommand, Debug)]
enum ScheduleCommand {
    /// Установить системное задание.
    Install(ScheduleInstallArgs),
    /// Удалить системное задание.
    Remove,
    /// Показать состояние задания.
    Status,
}

#[derive(Args, Debug)]
struct ScheduleInstallArgs {
    #[arg(long, value_parser = parse_schedule_mode, default_value = "daily")]
    mode: ScheduleMode,
    #[arg(long, default_value = "03:00")]
    time: String,
    /// Дни недели 1..7 через запятую (для weekly).
    #[arg(long)]
    weekdays: Option<String>,
    #[arg(long, default_value_t = 1)]
    day: u8,
    #[arg(long, default_value_t = 6)]
    hours: u32,
    /// Запускать без входа пользователя (требует прав администратора).
    #[arg(long)]
    logged_out: bool,
}

#[derive(Subcommand, Debug)]
enum RunsCommand {
    List {
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
    Show {
        id: String,
    },
}

#[derive(Subcommand, Debug)]
enum SettingsCommand {
    Show,
    SetArchive { path: PathBuf },
}

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("Ошибка: {error:#}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    let paths = match &cli.data_dir {
        Some(dir) => AppPaths::for_data_dir(dir),
        None => AppPaths::discover().context("не удалось определить каталог данных")?,
    };
    let _guard = mailbackup_runtime::init_logging(&paths.logs_dir, &cli.log_level).ok();
    let service = AppService::open(paths)
        .await
        .context("открытие приложения")?;

    match cli.command {
        Command::Backup(args) => backup(&service, args, cli.json).await,
        Command::Restore(args) => restore(&service, args, cli.json).await,
        Command::Verify(args) => verify(&service, args, cli.json).await,
        Command::Accounts { command } => accounts(&service, command, cli.json).await,
        Command::Schedule { command } => schedule(&service, command, cli.json).await,
        Command::Runs { command } => runs(&service, command, cli.json).await,
        Command::Settings { command } => settings(&service, command, cli.json).await,
    }
}

async fn backup(service: &std::sync::Arc<AppService>, args: BackupArgs, json: bool) -> Result<()> {
    let accounts = service.list_accounts().await?;
    let ids: Vec<i64> = if args.all || args.account.is_empty() {
        accounts
            .iter()
            .filter(|view| view.account.enabled)
            .map(|view| view.account.id)
            .collect()
    } else {
        let mut ids = Vec::new();
        for email in &args.account {
            let view = accounts
                .iter()
                .find(|view| view.account.email.eq_ignore_ascii_case(email))
                .with_context(|| format!("ящик {email} не найден"))?;
            ids.push(view.account.id);
        }
        ids
    };
    if ids.is_empty() {
        anyhow::bail!("нет ящиков для копирования");
    }
    if args.full {
        // Clearing cursors forces a full re-enumeration; the archive sink still
        // deduplicates by SHA-256, so already downloaded content is reused.
        for id in &ids {
            for kind in DataKind::ALL {
                service.db.clear_sync_state(*id, kind).await.ok();
            }
        }
    }
    let trigger = if args.scheduled {
        RunTrigger::Schedule
    } else {
        RunTrigger::Cli
    };
    let run_id = service.start_backup(ids, trigger).await?;
    let mut rx = service.subscribe();
    let status = wait_run(service, &run_id, &mut rx, json).await?;
    if json {
        let details = service.run_details(&run_id).await?;
        println!("{}", serde_json::to_string_pretty(&details)?);
    }
    match status {
        RunStatus::Success => Ok(()),
        RunStatus::Partial => {
            eprintln!("Завершено частично: часть типов данных не скопирована.");
            std::process::exit(2);
        }
        _ => anyhow::bail!("резервное копирование завершилось со статусом {status:?}"),
    }
}

async fn wait_run(
    service: &AppService,
    run_id: &str,
    rx: &mut tokio::sync::broadcast::Receiver<ServiceEvent>,
    json: bool,
) -> Result<RunStatus> {
    let mut last_print = Instant::now() - Duration::from_secs(10);
    loop {
        tokio::select! {
            event = rx.recv() => {
                match event {
                    Ok(ServiceEvent::BackupProgress(progress)) => {
                        if !json && (last_print.elapsed() >= Duration::from_millis(900)) {
                            last_print = Instant::now();
                            let email = progress.email.as_deref().unwrap_or("");
                            let kind = progress.kind.map(|kind| kind.as_str()).unwrap_or("");
                            let message = progress.message.as_deref().unwrap_or("");
                            eprintln!("[{email}] {kind}: {message} ({} обработано)", progress.current);
                        }
                    }
                    Ok(ServiceEvent::BackupError { email, kind, message, .. }) => {
                        if !json {
                            eprintln!(
                                "Ошибка {} {}: {message}",
                                email,
                                kind.map(|kind| kind.as_str()).unwrap_or("")
                            );
                        }
                    }
                    _ => {}
                }
            }
            _ = sleep(Duration::from_millis(700)) => {
                if let Some(run) = service.db.get_run(run_id).await? {
                    if run.status.is_finished() {
                        return Ok(run.status);
                    }
                } else {
                    anyhow::bail!("запуск {run_id} не найден");
                }
            }
        }
    }
}

async fn restore(
    service: &std::sync::Arc<AppService>,
    args: RestoreArgs,
    json: bool,
) -> Result<()> {
    if let Some(batch) = &args.batch {
        let content = std::fs::read_to_string(batch)
            .with_context(|| format!("чтение {}", batch.display()))?;
        let jobs = service.start_restore_batch(&content).await?;
        for job in jobs {
            wait_restore(service, &job, json).await?;
        }
        return Ok(());
    }
    let email = args.account.context("укажите --account или --batch")?;
    let accounts = service.list_accounts().await?;
    let source = accounts
        .iter()
        .find(|view| view.account.email.eq_ignore_ascii_case(&email))
        .with_context(|| format!("ящик {email} не найден"))?;
    let mut imap = source.account.imap.clone();
    if let Some(host) = args.imap_host {
        imap.host = host;
    }
    if let Some(port) = args.imap_port {
        imap.port = port;
    }
    let request = mailbackup_core::RestoreRequest {
        source_account_id: source.account.id,
        snapshot_id: args.snapshot,
        remote_ids: Vec::new(),
        target_email: args.to.unwrap_or_else(|| source.account.email.clone()),
        target_provider: Some(source.account.provider),
        target_imap: Some(imap),
        target_webdav: Some(
            args.webdav_url
                .map(|url| mailbackup_core::WebDavConfig {
                    url,
                    username: None,
                })
                .unwrap_or_else(|| source.account.webdav.clone()),
        ),
        target_caldav: Some(
            args.caldav_url
                .map(|url| mailbackup_core::DavConfig { url })
                .unwrap_or_else(|| source.account.caldav.clone()),
        ),
        target_carddav: Some(
            args.carddav_url
                .map(|url| mailbackup_core::DavConfig { url })
                .unwrap_or_else(|| source.account.carddav.clone()),
        ),
        kinds: Vec::new(),
        secrets: mailbackup_core::SecretInput {
            mail: args.mail_password,
            files: args.files_password,
            contacts: args.contacts_password,
            calendar: args.calendar_password,
        },
    };
    let job = service.start_restore(request).await?;
    wait_restore(service, &job, json).await?;
    Ok(())
}

async fn wait_restore(
    service: &std::sync::Arc<AppService>,
    job_id: &str,
    json: bool,
) -> Result<()> {
    let mut rx = service.subscribe();
    loop {
        tokio::select! {
            event = rx.recv() => {
                if let Ok(ServiceEvent::RestoreProgress { current, total, message, .. }) = event {
                    if !json {
                        eprintln!("Восстановление: {current}/{total} {}", message.unwrap_or_default());
                    }
                }
            }
            _ = sleep(Duration::from_millis(700)) => {
                if let Some(job) = service.restore_job(job_id).await? {
                    if job.status.is_finished() {
                        if json {
                            println!("{}", serde_json::to_string_pretty(&job)?);
                        }
                        if job.status == RunStatus::Success || job.status == RunStatus::Partial {
                            return Ok(());
                        }
                        anyhow::bail!("восстановление завершилось: {:?}", job.status);
                    }
                }
            }
        }
    }
}

async fn verify(service: &std::sync::Arc<AppService>, args: VerifyArgs, json: bool) -> Result<()> {
    let accounts = service.list_accounts().await?;
    let ids: Vec<i64> = if args.all || args.account.is_empty() {
        accounts.iter().map(|view| view.account.id).collect()
    } else {
        let mut ids = Vec::new();
        for email in &args.account {
            let view = accounts
                .iter()
                .find(|view| view.account.email.eq_ignore_ascii_case(email))
                .with_context(|| format!("ящик {email} не найден"))?;
            ids.push(view.account.id);
        }
        ids
    };
    let report = service.run_verify_now(ids, args.include_files).await?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "Проверено: {}, OK: {}, повреждено: {}, отсутствует: {}, пропущено: {}",
            report.checked, report.ok, report.corrupt, report.missing, report.skipped
        );
        for finding in &report.findings {
            println!(
                "[{:?}] {} {}: {}",
                finding.status,
                finding.email,
                finding.kind.as_str(),
                finding.relative_path
            );
        }
    }
    if report.corrupt > 0 || report.missing > 0 {
        if args.redownload {
            let marked = service.mark_for_redownload(&report.id).await?;
            if !json {
                eprintln!("Помечено для повторной загрузки: {marked}");
            }
        } else if !json {
            eprintln!(
                "Подсказка: запустите verify --redownload, чтобы перекачать повреждённые элементы."
            );
        }
        std::process::exit(1);
    }
    Ok(())
}

async fn accounts(
    service: &std::sync::Arc<AppService>,
    command: AccountsCommand,
    json: bool,
) -> Result<()> {
    match command {
        AccountsCommand::List => {
            let accounts = service.list_accounts().await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&accounts)?);
            } else {
                for view in accounts {
                    let statuses = view
                        .statuses
                        .iter()
                        .map(|status| format!("{}={:?}", status.kind.as_str(), status.state))
                        .collect::<Vec<_>>()
                        .join(" ");
                    println!(
                        "{} [{}] enabled={} {statuses}",
                        view.account.email,
                        view.account.provider.as_str(),
                        view.account.enabled
                    );
                }
            }
        }
        AccountsCommand::Add(args) => {
            let provider = if args.provider == "auto" {
                Provider::detect(&args.email)
            } else {
                Provider::parse(&args.provider)
            };
            let mut draft = AccountDraft {
                email: args.email.clone(),
                display_name: args.display_name,
                provider: Some(provider),
                enabled: true,
                imap: provider.default_imap(),
                webdav: provider.default_webdav(),
                files_mode: provider.default_files_mode(),
                caldav: provider.default_caldav(),
                carddav: provider.default_carddav(),
                secrets: mailbackup_core::SecretInput {
                    mail: args.mail_password,
                    files: args.files_password,
                    contacts: args.contacts_password,
                    calendar: args.calendar_password,
                },
            };
            if let Some(host) = args.imap_host {
                draft.imap.host = host;
                draft.imap.port = args.imap_port;
            }
            if let Some(url) = args.webdav_url {
                draft.webdav.url = url;
            }
            if let Some(url) = args.caldav_url {
                draft.caldav.url = url;
            }
            if let Some(url) = args.carddav_url {
                draft.carddav.url = url;
            }
            let view = service.save_account(draft).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&view)?);
            } else {
                println!("Ящик {} сохранён", view.account.email);
            }
        }
        AccountsCommand::Remove {
            email,
            delete_archive,
        } => {
            let view = find_account(service, &email).await?;
            service
                .delete_account(view.account.id, delete_archive)
                .await?;
            println!(
                "Ящик {email} удалён{}",
                if delete_archive {
                    " вместе с архивом"
                } else {
                    ""
                }
            );
        }
        AccountsCommand::Import { file } => {
            let content = std::fs::read_to_string(&file)
                .with_context(|| format!("чтение {}", file.display()))?;
            let report = service.import_accounts(&content).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "Создано: {}, обновлено: {}, ошибок: {}",
                    report.created,
                    report.updated,
                    report.errors.len()
                );
                for error in &report.errors {
                    eprintln!("  {error}");
                }
                eprintln!("\nВАЖНО: {}", report.warning);
            }
        }
        AccountsCommand::Template => {
            print!("{}", service.export_template());
        }
        AccountsCommand::Test { email } => {
            let view = find_account(service, &email).await?;
            let results = service.test_connection(view.account.id, Vec::new()).await?;
            for result in &results {
                println!(
                    "{:?}: {}",
                    result.kind,
                    if result.ok {
                        "OK".to_string()
                    } else {
                        result.error.clone().unwrap_or_else(|| "ошибка".into())
                    }
                );
            }
            if !results.is_empty() && results.iter().all(|result| !result.ok) {
                std::process::exit(1);
            }
        }
        AccountsCommand::SetPassword {
            email,
            kind,
            password,
        } => {
            let view = find_account(service, &email).await?;
            let password = match password {
                Some(password) => Some(password),
                None => Some(rpassword::prompt_password(format!(
                    "Пароль приложения ({}): ",
                    kind.as_str()
                ))?),
            };
            let presence: SecretPresence =
                service.set_secret(view.account.id, kind, password).await?;
            println!("Секреты обновлены: {presence:?}");
        }
    }
    Ok(())
}

async fn schedule(
    service: &std::sync::Arc<AppService>,
    command: ScheduleCommand,
    json: bool,
) -> Result<()> {
    match command {
        ScheduleCommand::Install(args) => {
            let mut settings: Settings = service.settings().await;
            settings.schedule = ScheduleSpec {
                enabled: true,
                mode: args.mode,
                time: args.time,
                weekdays: args
                    .weekdays
                    .as_deref()
                    .map(|value| {
                        value
                            .split(',')
                            .filter_map(|part| part.trim().parse::<u8>().ok())
                            .filter(|day| (1..=7).contains(day))
                            .collect()
                    })
                    .unwrap_or_default(),
                day_of_month: args.day,
                every_hours: args.hours,
                run_when_logged_out: args.logged_out,
            };
            service.save_settings(settings).await?;
            let message = service.install_os_schedule().await?;
            if json {
                println!("{}", serde_json::json!({"ok": true, "message": message}));
            } else {
                println!("{message}");
            }
        }
        ScheduleCommand::Remove => {
            println!("{}", service.remove_os_schedule().await?);
        }
        ScheduleCommand::Status => {
            println!("{}", service.os_schedule_status().await?);
        }
    }
    Ok(())
}

async fn runs(
    service: &std::sync::Arc<AppService>,
    command: RunsCommand,
    json: bool,
) -> Result<()> {
    match command {
        RunsCommand::List { limit } => {
            let runs = service.list_runs(limit).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&runs)?);
            } else {
                for run in runs {
                    println!(
                        "{} {:?} {:?} done={}/{} failed={}",
                        run.id,
                        run.status,
                        run.trigger,
                        run.accounts_done,
                        run.accounts_total,
                        run.accounts_failed
                    );
                }
            }
        }
        RunsCommand::Show { id } => {
            let details = service.run_details(&id).await?;
            println!("{}", serde_json::to_string_pretty(&details)?);
        }
    }
    Ok(())
}

async fn settings(
    service: &std::sync::Arc<AppService>,
    command: SettingsCommand,
    _json: bool,
) -> Result<()> {
    match command {
        SettingsCommand::Show => {
            println!(
                "{}",
                serde_json::to_string_pretty(&service.settings().await)?
            );
        }
        SettingsCommand::SetArchive { path } => {
            let mut settings = service.settings().await;
            settings.archive_dir = path;
            service.save_settings(settings).await?;
            println!("Папка архива обновлена");
        }
    }
    Ok(())
}

async fn find_account(
    service: &AppService,
    email: &str,
) -> Result<mailbackup_runtime::AccountView> {
    service
        .list_accounts()
        .await?
        .into_iter()
        .find(|view| view.account.email.eq_ignore_ascii_case(email))
        .with_context(|| format!("ящик {email} не найден"))
}

fn parse_secret_kind(value: &str) -> std::result::Result<SecretKind, String> {
    SecretKind::parse(value).ok_or_else(|| format!("неизвестный тип секрета: {value}"))
}

fn parse_schedule_mode(value: &str) -> std::result::Result<ScheduleMode, String> {
    match value {
        "daily" => Ok(ScheduleMode::Daily),
        "weekly" => Ok(ScheduleMode::Weekly),
        "monthly" => Ok(ScheduleMode::Monthly),
        "hours" | "hourly" => Ok(ScheduleMode::EveryHours),
        _ => Err(format!("неизвестный режим расписания: {value}")),
    }
}
