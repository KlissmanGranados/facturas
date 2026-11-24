//! Minimal Office Open XML spreadsheet (.xlsx) writer: inline strings,
//! numeric and date cells, a bold frozen header row with autofilter and
//! fixed column widths per sheet.

use chrono::{NaiveDate, NaiveDateTime};

use super::zip::{self, ZipError};

const MAX_SHEET_NAME: usize = 31;
/// Excel refuses (offers to repair) cells longer than this.
const MAX_CELL_CHARS: usize = 32_767;
const FORBIDDEN_SHEET_CHARS: [char; 7] = ['[', ']', ':', '*', '?', '/', '\\'];
const LETTERS: u32 = 26;

/// Cell style indexes in `styles.xml` (`cellXfs`).
const STYLE_HEADER: u8 = 1;
const STYLE_MONEY: u8 = 2;
const STYLE_RATE: u8 = 3;
const STYLE_DATE: u8 = 4;
const STYLE_INTEGER: u8 = 5;
const STYLE_WRAP: u8 = 6;

#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Text(String),
    /// Free text that may span several lines (wrapped).
    LongText(String),
    Money(f64),
    Rate(f64),
    Integer(i64),
    Date(NaiveDate),
    Empty,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub header: String,
    pub width: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Workbook {
    pub sheets: Vec<Sheet>,
    /// Excel number format of date cells, e.g. `dd/mm/yyyy`.
    pub date_format: String,
}

/// Characters allowed by XML 1.0, with markup escaped.
fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars().take(MAX_CELL_CHARS) {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c < ' ' || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// Column letters: 0 => A, 25 => Z, 26 => AA.
fn column_name(index: usize) -> String {
    let mut n = u32::try_from(index).unwrap_or(u32::MAX - 1) + 1;
    let mut letters = Vec::new();
    while n > 0 {
        let rem = (n - 1) % LETTERS;
        letters.push(char::from_u32(u32::from('A') + rem).unwrap_or('A'));
        n = (n - 1) / LETTERS;
    }
    letters.iter().rev().collect()
}

/// Excel serial day number (1900 date system, Lotus leap-year bug included).
fn serial_date(date: NaiveDate) -> i64 {
    let epoch = NaiveDate::from_ymd_opt(1899, 12, 30).unwrap_or_default();
    (date - epoch).num_days()
}

pub fn sheet_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !FORBIDDEN_SHEET_CHARS.contains(c))
        .take(MAX_SHEET_NAME)
        .collect();
    let trimmed = cleaned.trim().trim_matches('\'').trim();
    if trimmed.is_empty() {
        "Sheet".to_string()
    } else {
        trimmed.to_string()
    }
}

fn number(value: f64) -> String {
    if value.is_finite() {
        format!("{value}")
    } else {
        "0".to_string()
    }
}

fn cell_xml(reference: &str, cell: &Cell) -> String {
    let text = |value: &str, style: Option<u8>| {
        let style = style.map(|s| format!(" s=\"{s}\"")).unwrap_or_default();
        format!(
            "<c r=\"{reference}\" t=\"inlineStr\"{style}><is><t xml:space=\"preserve\">{}</t></is></c>",
            escape(value)
        )
    };
    let numeric =
        |value: String, style: u8| format!("<c r=\"{reference}\" s=\"{style}\"><v>{value}</v></c>");
    match cell {
        Cell::Text(value) => text(value, None),
        Cell::LongText(value) => text(value, Some(STYLE_WRAP)),
        Cell::Money(value) => numeric(number(*value), STYLE_MONEY),
        Cell::Rate(value) => numeric(number(*value), STYLE_RATE),
        Cell::Integer(value) => numeric(value.to_string(), STYLE_INTEGER),
        Cell::Date(date) => numeric(serial_date(*date).to_string(), STYLE_DATE),
        Cell::Empty => String::new(),
    }
}

fn last_cell(sheet: &Sheet) -> String {
    let columns = sheet.columns.len().max(1);
    format!("{}{}", column_name(columns - 1), sheet.rows.len() + 1)
}

fn sheet_xml(sheet: &Sheet) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">",
    );
    xml.push_str(&format!("<dimension ref=\"A1:{}\"/>", last_cell(sheet)));
    xml.push_str(
        "<sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"1\" topLeftCell=\"A2\" \
         activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews>",
    );
    xml.push_str("<cols>");
    for (index, column) in sheet.columns.iter().enumerate() {
        let n = index + 1;
        xml.push_str(&format!(
            "<col min=\"{n}\" max=\"{n}\" width=\"{}\" customWidth=\"1\"/>",
            number(column.width)
        ));
    }
    xml.push_str("</cols><sheetData>");
    xml.push_str("<row r=\"1\">");
    for (index, column) in sheet.columns.iter().enumerate() {
        let reference = format!("{}1", column_name(index));
        xml.push_str(
            &cell_xml(&reference, &Cell::Text(column.header.clone())).replacen(
                "t=\"inlineStr\"",
                &format!("t=\"inlineStr\" s=\"{STYLE_HEADER}\""),
                1,
            ),
        );
    }
    xml.push_str("</row>");
    for (row_index, row) in sheet.rows.iter().enumerate() {
        let r = row_index + 2;
        xml.push_str(&format!("<row r=\"{r}\">"));
        for (index, cell) in row.iter().enumerate() {
            xml.push_str(&cell_xml(&format!("{}{r}", column_name(index)), cell));
        }
        xml.push_str("</row>");
    }
    xml.push_str("</sheetData>");
    xml.push_str(&format!("<autoFilter ref=\"A1:{}\"/>", last_cell(sheet)));
    xml.push_str("</worksheet>");
    xml
}

fn content_types(sheets: usize) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
         <Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>",
    );
    for n in 1..=sheets {
        xml.push_str(&format!(
            "<Override PartName=\"/xl/worksheets/sheet{n}.xml\" \
             ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"
        ));
    }
    xml.push_str("</Types>");
    xml
}

const ROOT_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
    <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
    <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
    </Relationships>";

fn workbook_xml(workbook: &Workbook) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets>",
    );
    for (index, sheet) in workbook.sheets.iter().enumerate() {
        let n = index + 1;
        xml.push_str(&format!(
            "<sheet name=\"{}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>",
            escape(&sheet_name(&sheet.name))
        ));
    }
    xml.push_str("</sheets><definedNames>");
    for (index, sheet) in workbook.sheets.iter().enumerate() {
        let name = sheet_name(&sheet.name).replace('\'', "''");
        let last = last_cell(sheet);
        let (letters, digits) = last.split_at(last.find(|c: char| c.is_ascii_digit()).unwrap_or(0));
        xml.push_str(&format!(
            "<definedName name=\"_xlnm._FilterDatabase\" localSheetId=\"{index}\" hidden=\"1\">'{}'!$A$1:${letters}${digits}</definedName>",
            escape(&name)
        ));
    }
    xml.push_str("</definedNames></workbook>");
    xml
}

fn workbook_rels(sheets: usize) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for n in 1..=sheets {
        xml.push_str(&format!(
            "<Relationship Id=\"rId{n}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>"
        ));
    }
    let styles = sheets + 1;
    xml.push_str(&format!(
        "<Relationship Id=\"rId{styles}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>"
    ));
    xml.push_str("</Relationships>");
    xml
}

/// Style indexes must match the `STYLE_*` constants.
fn styles_xml(date_format: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
         <numFmts count=\"2\"><numFmt numFmtId=\"164\" formatCode=\"#,##0.00##\"/>\
         <numFmt numFmtId=\"165\" formatCode=\"{}\"/></numFmts>\
         <fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font>\
         <font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts>\
         <fills count=\"3\"><fill><patternFill patternType=\"none\"/></fill>\
         <fill><patternFill patternType=\"gray125\"/></fill>\
         <fill><patternFill patternType=\"solid\"><fgColor rgb=\"FFE8EEF7\"/><bgColor indexed=\"64\"/></patternFill></fill></fills>\
         <borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
         <cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
         <cellXfs count=\"7\">\
         <xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>\
         <xf numFmtId=\"0\" fontId=\"1\" fillId=\"2\" borderId=\"0\" xfId=\"0\" applyFont=\"1\" applyFill=\"1\"/>\
         <xf numFmtId=\"4\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/>\
         <xf numFmtId=\"164\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/>\
         <xf numFmtId=\"165\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/>\
         <xf numFmtId=\"1\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/>\
         <xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyAlignment=\"1\"><alignment wrapText=\"1\" vertical=\"top\"/></xf>\
         </cellXfs>\
         <cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>\
         </styleSheet>",
        escape(date_format)
    )
}

pub fn write(workbook: &Workbook, modified: NaiveDateTime) -> Result<Vec<u8>, ZipError> {
    let count = workbook.sheets.len();
    zip::in_memory(modified, |zip| {
        zip.add_file("[Content_Types].xml", content_types(count).as_bytes())?;
        zip.add_file("_rels/.rels", ROOT_RELS.as_bytes())?;
        zip.add_file("xl/workbook.xml", workbook_xml(workbook).as_bytes())?;
        zip.add_file(
            "xl/_rels/workbook.xml.rels",
            workbook_rels(count).as_bytes(),
        )?;
        zip.add_file(
            "xl/styles.xml",
            styles_xml(&workbook.date_format).as_bytes(),
        )?;
        for (index, sheet) in workbook.sheets.iter().enumerate() {
            zip.add_file(
                &format!("xl/worksheets/sheet{}.xml", index + 1),
                sheet_xml(sheet).as_bytes(),
            )?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::export::zip::read_entries;

    fn at() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 20)
            .unwrap()
            .and_hms_opt(15, 30, 0)
            .unwrap()
    }

    fn sample() -> Workbook {
        Workbook {
            date_format: "dd/mm/yyyy".into(),
            sheets: vec![
                Sheet {
                    name: "Facturas".into(),
                    columns: vec![
                        Column {
                            header: "Número".into(),
                            width: 12.0,
                        },
                        Column {
                            header: "Fecha".into(),
                            width: 12.0,
                        },
                        Column {
                            header: "Total".into(),
                            width: 14.0,
                        },
                        Column {
                            header: "Notas".into(),
                            width: 40.0,
                        },
                    ],
                    rows: vec![vec![
                        Cell::Text("000001".into()),
                        Cell::Date(NaiveDate::from_ymd_opt(2026, 11, 20).unwrap()),
                        Cell::Money(1234.5),
                        Cell::LongText("A & B <C>\nline\u{1}".into()),
                    ]],
                },
                Sheet {
                    name: "Conceptos: [todo]".into(),
                    columns: vec![Column {
                        header: "Cantidad".into(),
                        width: 10.0,
                    }],
                    rows: vec![vec![Cell::Integer(3)], vec![Cell::Empty]],
                },
            ],
        }
    }

    #[test]
    fn writes_every_package_part() {
        let bytes = write(&sample(), at()).unwrap();
        let names: Vec<String> = read_entries(&bytes).into_iter().map(|(n, _)| n).collect();
        assert_eq!(
            names,
            [
                "[Content_Types].xml",
                "_rels/.rels",
                "xl/workbook.xml",
                "xl/_rels/workbook.xml.rels",
                "xl/styles.xml",
                "xl/worksheets/sheet1.xml",
                "xl/worksheets/sheet2.xml",
            ]
        );
    }

    #[test]
    fn cells_are_typed_escaped_and_the_header_is_frozen_with_a_filter() {
        let bytes = write(&sample(), at()).unwrap();
        let entries = read_entries(&bytes);
        let part = |name: &str| {
            String::from_utf8(
                entries
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, data)| data.clone())
                    .unwrap(),
            )
            .unwrap()
        };
        let sheet = part("xl/worksheets/sheet1.xml");
        assert!(sheet.contains(
            "<c r=\"A1\" t=\"inlineStr\" s=\"1\"><is><t xml:space=\"preserve\">Número</t></is></c>"
        ));
        assert!(sheet.contains("<c r=\"B2\" s=\"4\"><v>46346</v></c>"));
        assert!(sheet.contains("<c r=\"C2\" s=\"2\"><v>1234.5</v></c>"));
        assert!(sheet.contains("A &amp; B &lt;C&gt;\nline</t>"));
        assert!(sheet.contains("state=\"frozen\""));
        assert!(sheet.contains("<autoFilter ref=\"A1:D2\"/>"));
        let workbook = part("xl/workbook.xml");
        assert!(workbook.contains("<sheet name=\"Facturas\" sheetId=\"1\" r:id=\"rId1\"/>"));
        assert!(workbook.contains("<sheet name=\"Conceptos todo\" sheetId=\"2\" r:id=\"rId2\"/>"));
        assert!(workbook.contains("'Facturas'!$A$1:$D$2"));
        assert!(part("xl/worksheets/sheet2.xml").contains("<c r=\"A2\" s=\"5\"><v>3</v></c>"));
        assert!(part("xl/styles.xml").contains("formatCode=\"dd/mm/yyyy\""));
        assert!(part("xl/_rels/workbook.xml.rels").contains("Target=\"styles.xml\""));
    }

    #[test]
    fn text_longer_than_an_excel_cell_is_cut() {
        let long = "x".repeat(MAX_CELL_CHARS + 10);
        assert_eq!(escape(&long).chars().count(), MAX_CELL_CHARS);
        assert_eq!(escape("a&b"), "a&amp;b");
    }

    #[test]
    fn column_names_and_serial_dates() {
        assert_eq!(column_name(0), "A");
        assert_eq!(column_name(25), "Z");
        assert_eq!(column_name(26), "AA");
        assert_eq!(column_name(27), "AB");
        assert_eq!(
            serial_date(NaiveDate::from_ymd_opt(1900, 3, 1).unwrap()),
            61
        );
        assert_eq!(sheet_name(" '' "), "Sheet");
        assert_eq!(sheet_name(&"x".repeat(40)).len(), 31);
    }
}
