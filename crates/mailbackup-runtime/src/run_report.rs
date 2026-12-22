//! Human-readable operator notifications for finished backup runs.
//!
//! The renderer is deliberately pure: it takes a [`RunReport`] snapshot and
//! returns a subject plus plain-text and HTML bodies. The SMTP transport sends
//! both bodies as `multipart/alternative`, so email clients pick the rich
//! version while plain-text readers and scripts still get a complete report.

use std::path::Path;

use chrono::{DateTime, Local, Utc};
use mailbackup_core::{RunAccount, RunStats, RunStatus, RunTrigger};

pub struct RunReport<'a> {
    pub run_id: &'a str,
    pub trigger: RunTrigger,
    pub status: RunStatus,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub accounts_total: i64,
    pub accounts_done: i64,
    pub accounts_failed: i64,
    pub stats: RunStats,
    pub error: Option<&'a str>,
    pub accounts: &'a [RunAccount],
    pub archive_dir: Option<&'a Path>,
    pub next_run: Option<DateTime<Utc>>,
    pub schedule_enabled: bool,
    pub generated_at: DateTime<Utc>,
}

pub struct RenderedRunReport {
    pub subject: String,
    pub plain: String,
    pub html: String,
}

pub fn render_run_report(report: &RunReport<'_>) -> RenderedRunReport {
    RenderedRunReport {
        subject: render_subject(report),
        plain: render_plain(report),
        html: render_html(report),
    }
}

fn status_label(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Running => "Выполняется",
        RunStatus::Success => "Успешно",
        RunStatus::Partial => "Частично",
        RunStatus::Failed => "Ошибка",
        RunStatus::Cancelled => "Остановлено",
    }
}

fn status_lead(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Running => "Резервное копирование ещё выполняется.",
        RunStatus::Success => "Резервное копирование завершено без ошибок.",
        RunStatus::Partial => {
            "Резервное копирование завершено частично: часть ящиков обработана с ошибками."
        }
        RunStatus::Failed => "Резервное копирование завершилось с ошибкой: требуется проверка.",
        RunStatus::Cancelled => "Запуск был остановлен до завершения.",
    }
}

fn status_colors(status: RunStatus) -> (&'static str, &'static str, &'static str) {
    match status {
        RunStatus::Running => ("#DBEAFE", "#93C5FD", "#1E40AF"),
        RunStatus::Success => ("#DCFCE7", "#86EFAC", "#166534"),
        RunStatus::Partial => ("#FEF3C7", "#FCD34D", "#92400E"),
        RunStatus::Failed => ("#FEE2E2", "#FCA5A5", "#991B1B"),
        RunStatus::Cancelled => ("#E2E8F0", "#CBD5E1", "#334155"),
    }
}

fn trigger_label(trigger: RunTrigger) -> &'static str {
    match trigger {
        RunTrigger::Manual => "Ручной запуск",
        RunTrigger::Schedule => "По расписанию",
        RunTrigger::Cli => "Командная строка (CLI)",
        RunTrigger::Restore => "Восстановление",
        RunTrigger::Verify => "Проверка",
    }
}

fn format_number(value: u64) -> String {
    let digits = value.to_string();
    let mut reversed = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            reversed.push(' ');
        }
        reversed.push(ch);
    }
    reversed.chars().rev().collect()
}

fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 Б".to_string();
    }
    let units = ["Б", "КБ", "МБ", "ГБ", "ТБ"];
    let mut value = bytes as f64;
    let mut index = 0;
    while value >= 1024.0 && index < units.len() - 1 {
        value /= 1024.0;
        index += 1;
    }
    if index == 0 {
        format!("{} {}", format_number(bytes), units[index])
    } else {
        format!("{value:.1}").replace('.', ",").to_string() + " " + units[index]
    }
}

fn format_volume(bytes: u64) -> String {
    if bytes == 0 {
        "0 Б".to_string()
    } else {
        format!("{} ({} байт)", format_bytes(bytes), format_number(bytes))
    }
}

fn format_local(value: DateTime<Utc>) -> String {
    let local = value.with_timezone(&Local);
    format!(
        "{} (UTC{})",
        local.format("%d.%m.%Y %H:%M:%S"),
        local.format("%:z")
    )
}

fn format_duration(start: DateTime<Utc>, end: DateTime<Utc>) -> String {
    let seconds = (end - start).num_seconds().max(0) as u64;
    if seconds == 0 {
        "< 1 с".to_string()
    } else if seconds < 60 {
        format!("{seconds} с")
    } else if seconds < 3600 {
        format!("{} мин {} с", seconds / 60, seconds % 60)
    } else {
        format!(
            "{} ч {} мин {} с",
            seconds / 3600,
            (seconds % 3600) / 60,
            seconds % 60
        )
    }
}

fn short_id(run_id: &str) -> String {
    let short: String = run_id.chars().take(8).collect();
    if short.len() < run_id.len() {
        format!("{short}…")
    } else {
        short
    }
}

fn render_subject(report: &RunReport<'_>) -> String {
    format!(
        "[MailBackup-Rust] {}: ящиков {}/{}, новых писем {}, ошибок {} — запуск {}",
        status_label(report.status),
        report.accounts_done,
        report.accounts_total,
        format_number(report.stats.mail_items),
        format_number(report.stats.errors),
        short_id(report.run_id),
    )
}

fn next_run_text(report: &RunReport<'_>) -> String {
    if !report.schedule_enabled {
        return "расписание отключено".to_string();
    }
    report
        .next_run
        .map(format_local)
        .unwrap_or_else(|| "не удалось рассчитать".to_string())
}

fn archive_dir_text(report: &RunReport<'_>) -> String {
    report
        .archive_dir
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "—".to_string())
}

fn clean_error(error: Option<&str>) -> Option<&str> {
    error.map(str::trim).filter(|text| !text.is_empty())
}

fn account_has_errors(account: &RunAccount) -> bool {
    if matches!(account.status, RunStatus::Failed | RunStatus::Partial) {
        return true;
    }
    account.status != RunStatus::Cancelled
        && account
            .error
            .as_deref()
            .map(str::trim)
            .is_some_and(|text| !text.is_empty())
}

fn plain_stats_lines(stats: &RunStats, indent: &str) -> String {
    format!(
        "{indent}Новых писем: {}\n\
         {indent}Новых файлов: {}\n\
         {indent}Новых контактов: {}\n\
         {indent}Новых событий календаря: {}\n\
         {indent}Объём новых данных: {}\n\
         {indent}Пропущено записей: {}\n\
         {indent}Ошибок: {}",
        format_number(stats.mail_items),
        format_number(stats.files),
        format_number(stats.contacts),
        format_number(stats.calendar),
        format_volume(stats.bytes),
        format_number(stats.skipped),
        format_number(stats.errors),
    )
}

fn render_plain(report: &RunReport<'_>) -> String {
    let mut out = String::new();
    out.push_str("MAILBACKUP-RUST — ОТЧЁТ О РЕЗЕРВНОМ КОПИРОВАНИИ\n");
    out.push_str("==================================================\n\n");
    out.push_str(&format!(
        "Статус: {}\n{}\n",
        status_label(report.status).to_uppercase(),
        status_lead(report.status)
    ));
    out.push_str(&format!(
        "Итог: обработано {} из {} ящиков; с ошибками {}.\n\n",
        report.accounts_done, report.accounts_total, report.accounts_failed
    ));

    out.push_str("ЗАПУСК\n");
    out.push_str("------\n");
    out.push_str(&format!("ID запуска: {}\n", report.run_id));
    out.push_str(&format!("Триггер: {}\n", trigger_label(report.trigger)));
    out.push_str(&format!("Начало: {}\n", format_local(report.started_at)));
    let finished = report.finished_at.unwrap_or(report.generated_at);
    out.push_str(&format!("Завершение: {}\n", format_local(finished)));
    out.push_str(&format!(
        "Длительность: {}\n",
        format_duration(report.started_at, finished)
    ));
    out.push_str(&format!("Папка архива: {}\n", archive_dir_text(report)));
    out.push_str(&format!("Следующий запуск: {}\n\n", next_run_text(report)));

    out.push_str("НОВЫЕ ДАННЫЕ ЗА ЗАПУСК\n");
    out.push_str("----------------------\n");
    out.push_str(&plain_stats_lines(&report.stats, ""));
    out.push_str("\n\n");

    let failed_accounts: Vec<&RunAccount> = report
        .accounts
        .iter()
        .filter(|account| account_has_errors(account))
        .collect();
    if !failed_accounts.is_empty() {
        out.push_str(&format!("ЯЩИКИ С ОШИБКАМИ ({})\n", failed_accounts.len()));
        out.push_str("-------------------\n");
        for (index, account) in failed_accounts.iter().enumerate() {
            out.push_str(&format!("{}. {}\n", index + 1, account.email));
            out.push_str(&format!("   Статус: {}\n", status_label(account.status)));
            let period = match (account.started_at, account.finished_at) {
                (Some(start), Some(end)) => format!(
                    "{} — {} ({})",
                    format_local(start),
                    format_local(end),
                    format_duration(start, end)
                ),
                (Some(start), None) => format!("{} — не завершён", format_local(start)),
                _ => "—".to_string(),
            };
            out.push_str(&format!("   Период: {period}\n"));
            if let Some(stats) = &account.stats {
                out.push_str(&format!(
                    "   Новых писем: {}; файлов: {}; контактов: {}; событий: {}\n",
                    format_number(stats.mail_items),
                    format_number(stats.files),
                    format_number(stats.contacts),
                    format_number(stats.calendar)
                ));
                out.push_str(&format!(
                    "   Объём новых данных: {}; пропущено: {}; ошибок: {}\n",
                    format_volume(stats.bytes),
                    format_number(stats.skipped),
                    format_number(stats.errors)
                ));
            } else {
                out.push_str("   Статистика по ящику недоступна.\n");
            }
            if let Some(error) = account
                .error
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
            {
                out.push_str("   Ошибка:\n");
                for line in error.lines() {
                    out.push_str(&format!("     {line}\n"));
                }
            }
            out.push('\n');
        }
    }

    let run_error = clean_error(report.error);
    if let Some(error) = run_error {
        out.push_str("ОШИБКИ ЗАПУСКА\n");
        out.push_str("--------------\n");
        out.push_str(error);
        out.push_str("\n\n");
    }

    out.push_str("--\n");
    out.push_str(&format!(
        "Письмо сформировано автоматически MailBackup-Rust {} · {}\n",
        env!("CARGO_PKG_VERSION"),
        format_local(report.generated_at)
    ));
    out.push_str("Настройки уведомлений: Настройки → Почта и уведомления.\n");
    out
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn html_multiline(value: &str) -> String {
    html_escape(value)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "<br>")
}

fn html_section_title(title: &str) -> String {
    format!(
        "<div style=\"margin:22px 0 10px 0;padding-bottom:8px;border-bottom:1px solid #E2E8F0;font-family:Arial,Helvetica,sans-serif;font-size:12px;font-weight:700;letter-spacing:1.2px;color:#0F766E;text-transform:uppercase;\">{}</div>",
        html_escape(title)
    )
}

fn html_kv(label: &str, value_html: &str) -> String {
    format!(
        "<tr><td style=\"padding:8px 14px 8px 0;width:38%;vertical-align:top;font-family:Arial,Helvetica,sans-serif;font-size:13px;line-height:1.45;color:#64748B;\">{}</td><td style=\"padding:8px 0;vertical-align:top;font-family:Arial,Helvetica,sans-serif;font-size:13px;line-height:1.45;color:#0F172A;word-break:break-word;\">{}</td></tr>",
        html_escape(label),
        value_html
    )
}

fn render_html(report: &RunReport<'_>) -> String {
    let status = report.status;
    let (badge_bg, badge_border, badge_text) = status_colors(status);
    let finished = report.finished_at.unwrap_or(report.generated_at);
    let outcome = clean_error(report.error);

    let mut html = String::new();
    html.push_str("<!DOCTYPE html>\n<html lang=\"ru\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n");
    html.push_str("<title>MailBackup-Rust: отчёт о резервном копировании</title>\n</head>\n");
    html.push_str("<body style=\"margin:0;padding:0;background-color:#EEF2F7;\">\n");
    html.push_str("<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" style=\"background-color:#EEF2F7;padding:24px 12px;\"><tr><td align=\"center\">\n");
    html.push_str("<table role=\"presentation\" width=\"720\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" style=\"width:100%;max-width:720px;background-color:#FFFFFF;border:1px solid #D7E0EC;border-radius:14px;overflow:hidden;\">\n");

    // Header
    html.push_str("<tr><td style=\"background-color:#0F2954;padding:24px 28px 22px 28px;border-bottom:4px solid #5EEAD4;\">");
    html.push_str("<div style=\"font-family:Arial,Helvetica,sans-serif;font-size:11px;font-weight:700;letter-spacing:2px;color:#5EEAD4;\">MAILBACKUP-RUST</div>");
    html.push_str("<div style=\"padding-top:6px;font-family:Arial,Helvetica,sans-serif;font-size:24px;line-height:1.25;font-weight:700;color:#F5F8FF;\">Отчёт о резервном копировании</div>");
    html.push_str(&format!(
        "<div style=\"padding-top:14px;\"><span style=\"display:inline-block;padding:5px 12px;border-radius:999px;background-color:{};border:1px solid {};font-family:Arial,Helvetica,sans-serif;font-size:13px;line-height:1.3;font-weight:700;color:{};\">{}</span></div>",
        badge_bg,
        badge_border,
        badge_text,
        html_escape(status_label(status))
    ));
    html.push_str("</td></tr>\n");

    // Intro
    html.push_str("<tr><td style=\"padding:24px 28px 0 28px;font-family:Arial,Helvetica,sans-serif;color:#0F172A;\">");
    html.push_str(&format!(
        "<p style=\"margin:0 0 8px 0;font-size:16px;line-height:1.5;font-weight:700;color:{};\">{}</p>",
        badge_text,
        html_escape(status_lead(status))
    ));
    let errors_value = if report.stats.errors > 0 {
        format!(
            "<strong style=\"color:#B91C1C;\">{}</strong>",
            format_number(report.stats.errors)
        )
    } else {
        format_number(report.stats.errors)
    };
    html.push_str(&format!(
        "<p style=\"margin:0;font-size:14px;line-height:1.6;color:#475569;\">Обработано <strong style=\"color:#0F172A;\">{} из {}</strong> ящиков. Новых писем: <strong style=\"color:#0F172A;\">{}</strong>; новых файлов: {}; контактов: {}; событий: {}; ошибок: {}.</p>",
        report.accounts_done,
        report.accounts_total,
        format_number(report.stats.mail_items),
        format_number(report.stats.files),
        format_number(report.stats.contacts),
        format_number(report.stats.calendar),
        errors_value
    ));
    html.push_str("</td></tr>\n");

    // Run details + totals
    html.push_str(
        "<tr><td style=\"padding:0 28px 24px 28px;font-family:Arial,Helvetica,sans-serif;\">",
    );
    html.push_str(&html_section_title("Параметры запуска"));
    html.push_str("<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" style=\"border-collapse:collapse;\">");
    html.push_str(&html_kv(
        "ID запуска",
        &format!(
            "<code style=\"font-family:Consolas,'Courier New',monospace;font-size:12px;line-height:1.4;color:#0F2954;\">{}</code>",
            html_escape(report.run_id)
        )
    ));
    html.push_str(&html_kv(
        "Триггер",
        &html_escape(trigger_label(report.trigger)),
    ));
    html.push_str(&html_kv(
        "Начало",
        &html_escape(&format_local(report.started_at)),
    ));
    html.push_str(&html_kv(
        "Завершение",
        &html_escape(&format_local(finished)),
    ));
    html.push_str(&html_kv(
        "Длительность",
        &html_escape(&format_duration(report.started_at, finished)),
    ));
    html.push_str(&html_kv(
        "Папка архива",
        &format!(
            "<span style=\"font-family:Consolas,'Courier New',monospace;font-size:12px;line-height:1.5;color:#334155;\">{}</span>",
            html_escape(&archive_dir_text(report))
        )
    ));
    html.push_str(&html_kv(
        "Следующий запуск",
        &html_escape(&next_run_text(report)),
    ));
    html.push_str("</table>");

    html.push_str(&html_section_title("Новые данные за запуск"));
    html.push_str("<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" style=\"border-collapse:collapse;\">");
    html.push_str(&html_kv(
        "Новых писем",
        &format!(
            "<strong style=\"font-size:17px;color:#0F2954;\">{}</strong>",
            format_number(report.stats.mail_items)
        ),
    ));
    html.push_str(&html_kv("Новых файлов", &format_number(report.stats.files)));
    html.push_str(&html_kv(
        "Новых контактов",
        &format_number(report.stats.contacts),
    ));
    html.push_str(&html_kv(
        "Новых событий календаря",
        &format_number(report.stats.calendar),
    ));
    html.push_str(&html_kv(
        "Объём новых данных",
        &html_escape(&format_volume(report.stats.bytes)),
    ));
    html.push_str(&html_kv(
        "Пропущено записей",
        &format_number(report.stats.skipped),
    ));
    html.push_str(&html_kv("Ошибок", &errors_value));
    html.push_str("</table>");

    // Only accounts that finished with errors are actionable for the operator.
    let failed_accounts: Vec<&RunAccount> = report
        .accounts
        .iter()
        .filter(|account| account_has_errors(account))
        .collect();
    if !failed_accounts.is_empty() {
        html.push_str(&html_section_title(&format!(
            "Ящики с ошибками ({})",
            failed_accounts.len()
        )));
    }
    for account in failed_accounts {
        let (acc_bg, acc_border, acc_text) = status_colors(account.status);
        html.push_str("<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" style=\"width:100%;margin:0 0 12px 0;background-color:#F8FAFC;border:1px solid #E2E8F0;border-radius:10px;border-collapse:separate;\"><tr><td style=\"padding:15px 16px;\">");
        html.push_str("<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\"><tr>");
        html.push_str(&format!(
            "<td style=\"vertical-align:top;padding:0 10px 6px 0;font-family:Arial,Helvetica,sans-serif;font-size:15px;line-height:1.35;font-weight:700;color:#0F172A;word-break:break-word;\">{}</td>",
            html_escape(&account.email)
        ));
        html.push_str(&format!(
            "<td align=\"right\" style=\"vertical-align:top;white-space:nowrap;padding:0 0 6px 0;\"><span style=\"display:inline-block;padding:3px 9px;border-radius:999px;background-color:{};border:1px solid {};font-family:Arial,Helvetica,sans-serif;font-size:11px;line-height:1.3;font-weight:700;color:{};\">{}</span></td>",
            acc_bg,
            acc_border,
            acc_text,
            html_escape(status_label(account.status))
        ));
        html.push_str("</tr></table>");
        let period = match (account.started_at, account.finished_at) {
            (Some(start), Some(end)) => format!(
                "{} — {} · {}",
                format_local(start),
                format_local(end),
                format_duration(start, end)
            ),
            (Some(start), None) => format!("{} — не завершён", format_local(start)),
            _ => "период выполнения недоступен".to_string(),
        };
        html.push_str(&format!(
            "<div style=\"margin:0 0 10px 0;font-family:Arial,Helvetica,sans-serif;font-size:12px;line-height:1.5;color:#64748B;\">Период: {}</div>",
            html_escape(&period)
        ));
        if let Some(stats) = &account.stats {
            html.push_str(&format!(
                "<div style=\"font-family:Arial,Helvetica,sans-serif;font-size:13px;line-height:1.6;color:#0F172A;\"><strong>Новые данные:</strong> писем — <strong>{}</strong>; файлов — {}; контактов — {}; событий — {}.</div>",
                format_number(stats.mail_items),
                format_number(stats.files),
                format_number(stats.contacts),
                format_number(stats.calendar)
            ));
            html.push_str(&format!(
                "<div style=\"margin-top:2px;font-family:Arial,Helvetica,sans-serif;font-size:12px;line-height:1.55;color:#64748B;\">Объём новых данных: {} · пропущено: {} · ошибок: {}</div>",
                html_escape(&format_volume(stats.bytes)),
                format_number(stats.skipped),
                format_number(stats.errors)
            ));
        } else {
            html.push_str("<div style=\"font-family:Arial,Helvetica,sans-serif;font-size:12px;line-height:1.5;color:#64748B;\">Статистика по ящику недоступна.</div>");
        }
        if let Some(error) = account
            .error
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            html.push_str(&format!(
                "<div style=\"margin-top:10px;padding:10px 12px;background-color:#FEF2F2;border-left:3px solid #DC2626;border-radius:4px;\"><div style=\"margin-bottom:4px;font-family:Arial,Helvetica,sans-serif;font-size:12px;line-height:1.4;font-weight:700;color:#991B1B;\">Ошибка</div><div style=\"font-family:Consolas,'Courier New',monospace;font-size:12px;line-height:1.55;color:#7F1D1D;word-break:break-word;\">{}</div></div>",
                html_multiline(error)
            ));
        }
        html.push_str("</td></tr></table>\n");
    }

    if let Some(error) = outcome {
        html.push_str(&html_section_title("Ошибки запуска"));
        html.push_str(&format!(
            "<div style=\"margin:0 0 6px 0;padding:12px 14px;background-color:#FEF2F2;border-left:3px solid #DC2626;border-radius:4px;font-family:Consolas,'Courier New',monospace;font-size:12px;line-height:1.6;color:#7F1D1D;word-break:break-word;\">{}</div>",
            html_multiline(error)
        ));
    }
    html.push_str("</td></tr>\n");

    // Footer
    html.push_str("<tr><td style=\"padding:18px 28px 22px 28px;background-color:#F8FAFC;border-top:1px solid #E2E8F0;font-family:Arial,Helvetica,sans-serif;font-size:12px;line-height:1.6;color:#64748B;\">");
    html.push_str(&format!(
        "Письмо сформировано автоматически MailBackup-Rust {}.<br>Время формирования: {}",
        env!("CARGO_PKG_VERSION"),
        html_escape(&format_local(report.generated_at))
    ));
    html.push_str("<br>Настройки уведомлений: Настройки → Почта и уведомления.</td></tr>\n");
    html.push_str("</table>\n</td></tr></table>\n</body>\n</html>\n");
    html
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn sample_report<'a>(
        accounts: &'a [RunAccount],
        error: Option<&'a str>,
        archive_dir: &'a Path,
        next_run: Option<DateTime<Utc>>,
    ) -> RunReport<'a> {
        RunReport {
            run_id: "87eb57d7-530b-40cf-9152-9aa4252dec61",
            trigger: RunTrigger::Manual,
            status: RunStatus::Success,
            started_at: Utc.with_ymd_and_hms(2026, 12, 21, 9, 15, 0).unwrap(),
            finished_at: Some(Utc.with_ymd_and_hms(2026, 12, 21, 9, 16, 23).unwrap()),
            accounts_total: 1,
            accounts_done: 1,
            accounts_failed: 0,
            stats: RunStats {
                mail_items: 1623,
                bytes: 153_600_000,
                ..RunStats::default()
            },
            error,
            accounts,
            archive_dir: Some(archive_dir),
            next_run,
            schedule_enabled: true,
            generated_at: Utc.with_ymd_and_hms(2026, 12, 21, 9, 16, 24).unwrap(),
        }
    }

    #[test]
    fn report_contains_operator_details_and_escapes_html() {
        let accounts = [
            RunAccount {
                run_id: "87eb57d7-530b-40cf-9152-9aa4252dec61".to_string(),
                account_id: 70,
                email: "ferum666@gmail.com".to_string(),
                status: RunStatus::Success,
                started_at: Some(Utc.with_ymd_and_hms(2026, 12, 21, 9, 15, 0).unwrap()),
                finished_at: Some(Utc.with_ymd_and_hms(2026, 12, 21, 9, 16, 22).unwrap()),
                error: None,
                stats: Some(RunStats {
                    mail_items: 1623,
                    bytes: 153_600_000,
                    skipped: 4,
                    errors: 0,
                    ..RunStats::default()
                }),
            },
            RunAccount {
                run_id: "87eb57d7-530b-40cf-9152-9aa4252dec61".to_string(),
                account_id: 71,
                email: "second@example.com".to_string(),
                status: RunStatus::Failed,
                started_at: Some(Utc.with_ymd_and_hms(2026, 12, 21, 9, 15, 0).unwrap()),
                finished_at: Some(Utc.with_ymd_and_hms(2026, 12, 21, 9, 16, 20).unwrap()),
                error: Some("IMAP <timeout> & retry".to_string()),
                stats: Some(RunStats {
                    errors: 1,
                    ..RunStats::default()
                }),
            },
        ];
        let archive = Path::new(r"E:\MailBackup-Archive");
        let next = Some(Utc.with_ymd_and_hms(2026, 12, 22, 10, 15, 0).unwrap());
        let mut report = sample_report(
            &accounts,
            Some("second@example.com: IMAP <timeout> & retry"),
            archive,
            next,
        );
        report.status = RunStatus::Partial;
        report.accounts_total = 2;
        report.accounts_failed = 1;
        report.stats.errors = 1;
        let rendered = render_run_report(&report);

        assert_eq!(
            rendered.subject,
            "[MailBackup-Rust] Частично: ящиков 1/2, новых писем 1 623, ошибок 1 — запуск 87eb57d7…"
        );
        assert!(rendered
            .plain
            .contains("87eb57d7-530b-40cf-9152-9aa4252dec61"));
        assert!(rendered.plain.contains("Ручной запуск"));
        assert!(rendered.plain.contains("Новых писем: 1 623"));
        assert!(!rendered.plain.contains("ferum666@gmail.com"));
        assert!(rendered.plain.contains("ЯЩИКИ С ОШИБКАМИ (1)"));
        assert!(rendered.plain.contains("second@example.com"));
        assert!(rendered
            .plain
            .contains("Ошибка:\n     IMAP <timeout> & retry"));
        assert!(rendered.html.contains("IMAP &lt;timeout&gt; &amp; retry"));
        assert!(!rendered.html.contains("IMAP <timeout>"));
        assert!(rendered
            .html
            .contains("87eb57d7-530b-40cf-9152-9aa4252dec61"));
        assert!(rendered.html.contains("Новые данные за запуск"));
        assert!(rendered.plain.contains("ОШИБКИ ЗАПУСКА"));
        assert!(rendered.html.contains("Ошибки запуска"));
        assert!(!rendered.html.contains("ferum666@gmail.com"));
        assert!(rendered.html.contains("Ящики с ошибками (1)"));
    }
}
