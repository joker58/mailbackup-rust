use std::fs::File;
use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

pub struct DashboardRow {
    pub email: String,
    pub messages: i64,
    pub bytes: i64,
    pub last_backup: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub calendars: String,
    pub contacts: String,
    pub files: String,
}

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            ch if ch.is_control() => out.push(' '),
            ch => out.push(ch),
        }
    }
    out
}

fn text_cell(reference: &str, value: &str) -> String {
    if value.is_empty() {
        format!("<c r=\"{reference}\"/>")
    } else {
        format!(
            "<c r=\"{reference}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
            escape(value)
        )
    }
}

fn number_cell(reference: &str, value: i64) -> String {
    format!("<c r=\"{reference}\"><v>{value}</v></c>")
}

pub fn write_xlsx(rows: &[DashboardRow], path: &Path) -> Result<(), String> {
    let headers = [
        "Ящик",
        "Писем",
        "Объём писем, байт",
        "Последний бэкап",
        "IMAP сервер",
        "Порт",
        "Календари (CalDAV)",
        "Контакты (CardDAV)",
        "Файлы (WebDAV)",
    ];
    let mut sheet = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews>
<cols><col min="1" max="1" width="34" customWidth="1"/><col min="2" max="2" width="10" customWidth="1"/><col min="3" max="3" width="20" customWidth="1"/><col min="4" max="4" width="20" customWidth="1"/><col min="5" max="9" width="42" customWidth="1"/></cols>
<sheetData>
"#,
    );
    sheet.push_str("<row r=\"1\">");
    for (index, header) in headers.iter().enumerate() {
        let column = (b'A' + index as u8) as char;
        sheet.push_str(&text_cell(&format!("{column}1"), header));
    }
    sheet.push_str("</row>");
    for (row_index, row) in rows.iter().enumerate() {
        let number = row_index + 2;
        sheet.push_str(&format!("<row r=\"{number}\">"));
        sheet.push_str(&text_cell(&format!("A{number}"), &row.email));
        sheet.push_str(&number_cell(&format!("B{number}"), row.messages));
        sheet.push_str(&number_cell(&format!("C{number}"), row.bytes));
        sheet.push_str(&text_cell(&format!("D{number}"), &row.last_backup));
        sheet.push_str(&text_cell(&format!("E{number}"), &row.imap_host));
        sheet.push_str(&number_cell(&format!("F{number}"), row.imap_port as i64));
        sheet.push_str(&text_cell(&format!("G{number}"), &row.calendars));
        sheet.push_str(&text_cell(&format!("H{number}"), &row.contacts));
        sheet.push_str(&text_cell(&format!("I{number}"), &row.files));
        sheet.push_str("</row>");
    }
    sheet.push_str("</sheetData>");
    if !rows.is_empty() {
        sheet.push_str(&format!("<autoFilter ref=\"A1:I{}\"/>", rows.len() + 1));
    }
    sheet.push_str("</worksheet>");

    let workbook = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="Dashboard" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#;
    let workbook_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#;
    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#;

    let file = File::create(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, contents) in [
        ("[Content_Types].xml", content_types),
        ("_rels/.rels", root_rels),
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", workbook_rels),
        ("xl/worksheets/sheet1.xml", sheet.as_str()),
    ] {
        zip.start_file(name, options)
            .map_err(|error| format!("xlsx entry {name}: {error}"))?;
        zip.write_all(contents.as_bytes())
            .map_err(|error| format!("xlsx write {name}: {error}"))?;
    }
    zip.finish()
        .map_err(|error| format!("xlsx finish: {error}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_xlsx_archive() {
        let path = std::env::temp_dir().join("mailbackup-dashboard-test.xlsx");
        let rows = vec![DashboardRow {
            email: "user@example.org".into(),
            messages: 42,
            bytes: 1024,
            last_backup: "13.12.2026 10:00".into(),
            imap_host: "imap.example.org".into(),
            imap_port: 993,
            calendars: "https://example.org/cal".into(),
            contacts: "https://example.org/card".into(),
            files: "https://example.org/files".into(),
        }];
        write_xlsx(&rows, &path).unwrap();
        let file = File::open(&path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        assert!(archive.by_name("xl/worksheets/sheet1.xml").is_ok());
        let _ = std::fs::remove_file(path);
    }
}
