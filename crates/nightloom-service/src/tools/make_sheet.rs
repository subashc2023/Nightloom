//! `make_sheet` (nightshift item 1308, phase 2 of 1263): the model makes a
//! spreadsheet — an `.xlsx`, a `.csv` or a `.tsv` — from rows it already
//! has, with nothing to install, and hands it to the user in the same call.
//!
//! Why (1263, inferred from his screenshot of 2026-12-14): asked for a
//! spreadsheet, a model wrote a CSV, rebuilt it as `.xlsx` for formatting,
//! found `openpyxl` missing, installed it into a uv env, hit a font error
//! and retried — six steps and ~40 s for a file. This writes the file here,
//! in Rust, with the `zip` crate the service already carries.
//!
//! **What it writes.** An xlsx gets one worksheet per sheet asked for, the
//! first row bold and frozen as the header, columns sized to their text, and
//! a cell per value: a JSON number is a number cell, `true`/`false` a
//! boolean, a string starting with `=` a formula (recalculated when the file
//! opens: `fullCalcOnLoad`), any other string text, `null` blank. Strings go
//! in the shared-string table, which every reader takes (Excel, Numbers,
//! Google Sheets, the sheet card's reader, `attach.rs`'s). A csv or tsv is
//! one sheet, RFC 4180 quoted (a tsv's tabs and newlines in a cell become
//! spaces).
//!
//! **The path rule** is `send_file`'s: the path resolves inside the chat's
//! folder through [`Root`]; anything outside is refused with the fix. An
//! existing file is refused unless `replace` is true, so a sheet the user
//! edited is never overwritten by a model that guessed a name.
//!
//! **Handed over.** After the write the file goes through
//! [`send_file::deliver`], and the result ends with `send_file`'s marker
//! line, so the reply draws it the same way: the sheet card (item 1263) in
//! the Mac chat, its asides and the phone page.
//!
//! `Effect::Mutating`: it writes a file in the user's folder, as
//! `write_file` does.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use nightloom_core::ToolDef;
use nightloom_core::tool::{CancellationToken, Effect, Tool};
use serde_json::{Value, json};

use super::send_file::{self, MARKER, SentFile};
use super::{Root, blocking, path_arg};

/// The tool's name on the API engine, and its middle on the CLI's:
/// `mcp__nightloom__make_sheet`.
pub const NAME: &str = "make_sheet";

/// The most cells one call writes. Past it the call is refused, not cut.
pub const MAX_CELLS: usize = 500_000;
/// The most sheets one workbook gets.
pub const MAX_SHEETS: usize = 50;

/// One sheet as asked for: its tab name and its rows, header first.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Value>>,
}

/// The file's kind, from its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Xlsx,
    Csv,
    Tsv,
}

fn kind_of(path: &str) -> Option<Kind> {
    let ext = Path::new(path)
        .extension()?
        .to_string_lossy()
        .to_ascii_lowercase();
    match ext.as_str() {
        "xlsx" => Some(Kind::Xlsx),
        "csv" => Some(Kind::Csv),
        "tsv" => Some(Kind::Tsv),
        _ => None,
    }
}

/// The sheets an input asks for: `sheets: [{name, rows}]`, or `rows` alone
/// for one sheet.
pub fn sheets_of(input: &Value) -> Result<Vec<Sheet>, String> {
    let rows_of = |v: &Value, at: &str| -> Result<Vec<Vec<Value>>, String> {
        let rows = v.as_array().ok_or_else(|| {
            format!("{at} must be an array of rows, each an array of cells (strings, numbers, booleans or null)")
        })?;
        rows.iter()
            .enumerate()
            .map(|(i, r)| {
                r.as_array().cloned().ok_or_else(|| {
                    format!(
                        "{at}[{i}] is not an array: each row is an array of cells, header row first"
                    )
                })
            })
            .collect()
    };
    if let Some(list) = input.get("sheets").filter(|v| !v.is_null()) {
        let list = list
            .as_array()
            .ok_or("sheets must be an array of {name, rows}")?;
        if list.is_empty() {
            return Err("sheets is empty: give at least one {name, rows}".into());
        }
        return list
            .iter()
            .enumerate()
            .map(|(i, s)| {
                Ok(Sheet {
                    name: s["name"]
                        .as_str()
                        .map(String::from)
                        .unwrap_or_else(|| format!("Sheet{}", i + 1)),
                    rows: rows_of(&s["rows"], &format!("sheets[{i}].rows"))?,
                })
            })
            .collect();
    }
    if let Some(rows) = input.get("rows").filter(|v| !v.is_null()) {
        return Ok(vec![Sheet {
            name: input["sheet_name"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| "Sheet1".into()),
            rows: rows_of(rows, "rows")?,
        }]);
    }
    Err(
        "missing required argument: rows (an array of rows, header row first) or sheets \
         (an array of {name, rows}, for a workbook with several tabs)"
            .into(),
    )
}

/// A cell's text for a csv/tsv, and for an xlsx string: a number as JSON
/// writes it, a boolean as TRUE/FALSE, null blank, an object or array as its
/// JSON.
fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => (if *b { "TRUE" } else { "FALSE" }).into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) || s.starts_with(' ') || s.ends_with(' ') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// A csv (RFC 4180, CRLF) or tsv of one sheet.
fn delimited(sheet: &Sheet, kind: Kind) -> String {
    let mut out = String::new();
    for row in &sheet.rows {
        let cells: Vec<String> = row
            .iter()
            .map(|v| {
                let mut t = text(v);
                // A text cell that would run as a formula in a spreadsheet app gets a
                // leading ' (formulas are for .xlsx only). Numbers are not touched.
                if matches!(v, Value::String(_)) && t.starts_with(['=', '+', '-', '@']) {
                    t.insert(0, '\'');
                }
                if kind == Kind::Tsv {
                    t.replace(['\t', '\r', '\n'], " ")
                } else {
                    csv_field(&t)
                }
            })
            .collect();
        out.push_str(&cells.join(if kind == Kind::Tsv { "\t" } else { "," }));
        out.push_str("\r\n");
    }
    out
}

/// XML-escaped, with the characters XML 1.0 cannot carry dropped.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// "A", "B", … "Z", "AA".
fn col_letter(c: usize) -> String {
    let mut s = Vec::new();
    let mut n = c + 1;
    while n > 0 {
        s.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).expect("ascii")
}

/// Excel's tab-name rule: 1–31 characters, none of `[]:*?/\`, not quoted at
/// either end, unique (case-blind) in the workbook.
fn tab_names(sheets: &[Sheet]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, s) in sheets.iter().enumerate() {
        let clean: String = s
            .name
            .chars()
            .map(|c| {
                if matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\') || c.is_control() {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        let clean = clean.trim().trim_matches('\'').trim().to_string();
        let base: String = if clean.is_empty() {
            format!("Sheet{}", i + 1)
        } else {
            clean.chars().take(31).collect()
        };
        let mut name = base.clone();
        let mut n = 2;
        while out.iter().any(|o| o.eq_ignore_ascii_case(&name)) {
            let tail = format!(" ({n})");
            let keep = 31usize.saturating_sub(tail.chars().count());
            name = format!("{}{tail}", base.chars().take(keep).collect::<String>());
            n += 1;
        }
        out.push(name);
    }
    out
}

/// The workbook's bytes: a zip of the parts Excel requires and no more.
pub fn xlsx_bytes(sheets: &[Sheet]) -> Result<Vec<u8>, String> {
    let names = tab_names(sheets);
    // The shared strings, each once.
    let mut strings: Vec<String> = Vec::new();
    let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut string_at = |s: &str| -> usize {
        if let Some(&i) = index.get(s) {
            return i;
        }
        strings.push(s.to_string());
        index.insert(s.to_string(), strings.len() - 1);
        strings.len() - 1
    };
    let mut parts: Vec<String> = Vec::new();
    for sheet in sheets {
        let width = sheet.rows.iter().map(Vec::len).max().unwrap_or(0);
        // Each column's width in characters: its longest text, 6 to 60.
        let mut chars = vec![6usize; width];
        for row in &sheet.rows {
            for (c, v) in row.iter().enumerate() {
                let n = text(v)
                    .lines()
                    .map(|l| l.chars().count())
                    .max()
                    .unwrap_or(0);
                chars[c] = chars[c].max((n + 2).min(60));
            }
        }
        let mut x = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
        );
        if sheet.rows.len() > 1 {
            x.push_str(r#"<sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews>"#);
        }
        if width > 0 {
            x.push_str("<cols>");
            for (c, w) in chars.iter().enumerate() {
                let _ = write!(
                    x,
                    r#"<col min="{n}" max="{n}" width="{w}" customWidth="1"/>"#,
                    n = c + 1
                );
            }
            x.push_str("</cols>");
        }
        x.push_str("<sheetData>");
        for (r, row) in sheet.rows.iter().enumerate() {
            let _ = write!(x, r#"<row r="{}">"#, r + 1);
            // The header row is bold (style 1).
            let style = if r == 0 && sheet.rows.len() > 1 {
                r#" s="1""#
            } else {
                ""
            };
            for (c, v) in row.iter().enumerate() {
                let at = format!("{}{}", col_letter(c), r + 1);
                match v {
                    Value::Null => {}
                    Value::Number(n) => {
                        let _ = write!(x, r#"<c r="{at}"{style}><v>{n}</v></c>"#);
                    }
                    Value::Bool(b) => {
                        let _ =
                            write!(x, r#"<c r="{at}"{style} t="b"><v>{}</v></c>"#, u8::from(*b));
                    }
                    Value::String(s) if s.len() > 1 && s.starts_with('=') => {
                        let _ = write!(x, r#"<c r="{at}"{style}><f>{}</f></c>"#, esc(&s[1..]));
                    }
                    Value::String(s) if s.is_empty() => {}
                    other => {
                        let i = string_at(&text(other));
                        let _ = write!(x, r#"<c r="{at}"{style} t="s"><v>{i}</v></c>"#);
                    }
                }
            }
            x.push_str("</row>");
        }
        x.push_str("</sheetData></worksheet>");
        parts.push(x);
    }
    let mut sst = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="{n}" uniqueCount="{n}">"#,
        n = strings.len()
    );
    for s in &strings {
        let keep = if s.starts_with(char::is_whitespace) || s.ends_with(char::is_whitespace) {
            r#" xml:space="preserve""#
        } else {
            ""
        };
        let _ = write!(sst, "<si><t{keep}>{}</t></si>", esc(s));
    }
    sst.push_str("</sst>");

    let mut types = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>"#,
    );
    let mut wb = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>"#,
    );
    let mut rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    for (i, name) in names.iter().enumerate() {
        let n = i + 1;
        let _ = write!(
            types,
            r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
        );
        let _ = write!(
            wb,
            r#"<sheet name="{}" sheetId="{n}" r:id="rId{n}"/>"#,
            esc(name)
        );
        let _ = write!(
            rels,
            r#"<Relationship Id="rId{n}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{n}.xml"/>"#
        );
    }
    types.push_str("</Types>");
    wb.push_str(r#"</sheets><calcPr calcId="191029" fullCalcOnLoad="1"/></workbook>"#);
    let k = names.len();
    let _ = write!(
        rels,
        r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#,
        k + 1,
        k + 2
    );
    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
    let styles = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#;

    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let o = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let mut put = |name: &str, body: &str| -> Result<(), String> {
            z.start_file(name, o).map_err(|e| e.to_string())?;
            z.write_all(body.as_bytes()).map_err(|e| e.to_string())
        };
        put("[Content_Types].xml", &types)?;
        put("_rels/.rels", root_rels)?;
        put("xl/workbook.xml", &wb)?;
        put("xl/_rels/workbook.xml.rels", &rels)?;
        put("xl/styles.xml", styles)?;
        put("xl/sharedStrings.xml", &sst)?;
        for (i, part) in parts.iter().enumerate() {
            put(&format!("xl/worksheets/sheet{}.xml", i + 1), part)?;
        }
        z.finish().map_err(|e| e.to_string())?;
    }
    Ok(buf.into_inner())
}

/// Write the sheet into the chat's folder, then hand it over: the whole
/// rule, synchronous, for the tool's blocking thread and for tests.
pub fn make(
    root: &Path,
    store: &Path,
    arg: &str,
    sheets: &[Sheet],
    replace: bool,
    caption: Option<String>,
) -> Result<SentFile, String> {
    let kind = kind_of(arg).ok_or_else(|| {
        format!(
            "\"{arg}\" does not end in .xlsx, .csv or .tsv. Name the file for the kind you \
             want: .xlsx for formatting or several tabs, .csv for plain rows."
        )
    })?;
    if sheets.len() > MAX_SHEETS {
        return Err(format!(
            "{} sheets is over make_sheet's limit of {MAX_SHEETS}.",
            sheets.len()
        ));
    }
    if kind != Kind::Xlsx && sheets.len() > 1 {
        return Err(format!(
            "a .{} file holds one sheet, and {} were given. Name the file .xlsx for several \
             tabs, or make one file per sheet.",
            if kind == Kind::Csv { "csv" } else { "tsv" },
            sheets.len()
        ));
    }
    let cells: usize = sheets
        .iter()
        .flat_map(|s| s.rows.iter())
        .map(Vec::len)
        .sum();
    if cells > MAX_CELLS {
        return Err(format!(
            "{cells} cells is over make_sheet's limit of {MAX_CELLS}. Write the data with a \
             script instead, then hand it over with send_file."
        ));
    }
    let outside = || {
        format!(
            "\"{arg}\" is outside this chat's folder ({}), and make_sheet writes only inside \
             it. Give a path inside the folder, such as \"{}\".",
            root.display(),
            Path::new(arg)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "sheet.xlsx".into())
        )
    };
    let path: PathBuf = Root::new(root.to_path_buf())
        .resolve(arg)
        .map_err(|_| outside())?;
    let real_root = root.canonicalize().map_err(|_| outside())?;
    if let Some(parent) = path.parent() {
        // `Root::resolve` checked the deepest existing ancestor; what is made
        // under it stays under it.
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not make the folder for \"{arg}\": {e}"))?;
        let real_parent = parent.canonicalize().map_err(|e| e.to_string())?;
        if !real_parent.starts_with(&real_root) {
            return Err(outside());
        }
    }
    match std::fs::symlink_metadata(&path) {
        Ok(m) if m.is_dir() => {
            return Err(format!(
                "\"{arg}\" is a folder. Give a file name ending in .xlsx, .csv or .tsv."
            ));
        }
        Ok(_) if !replace => {
            return Err(format!(
                "\"{arg}\" already exists. Pass replace: true to write over it (only when the \
                 user asked for that file to change), or choose another name."
            ));
        }
        Ok(m) if m.file_type().is_symlink() => {
            // Never write through a link: the file it names may be outside.
            return Err(outside());
        }
        _ => {}
    }
    let bytes = match kind {
        Kind::Xlsx => xlsx_bytes(sheets)?,
        Kind::Csv | Kind::Tsv => delimited(&sheets[0], kind).into_bytes(),
    };
    let dir = path.parent().unwrap_or(root);
    let tmp = dir.join(format!(".make_sheet.{}.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::write(&tmp, &bytes).map_err(|e| format!("could not write \"{arg}\": {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("could not write \"{arg}\": {e}")
    })?;
    send_file::deliver(root, store, arg, caption)
}

/// The result the model reads: what happened, then `send_file`'s line.
pub fn result_text(arg: &str, sheets: &[Sheet], sent: &SentFile) -> String {
    let rows: usize = sheets.iter().map(|s| s.rows.len()).sum();
    format!(
        "Wrote \"{arg}\" ({} sheet{}, {rows} row{} with the header, {}) and sent it to the user: \
         it shows in your reply as a table they can sort, with Open and Reveal for the file. \
         Mention it in a sentence; do not paste its contents.\n{MARKER}{}",
        sheets.len(),
        if sheets.len() == 1 { "" } else { "s" },
        if rows == 1 { "" } else { "s" },
        send_file::human_size(sent.size),
        serde_json::to_string(sent).expect("plain fields serialize")
    )
}

/// The tool. One per chat: `root` is the chat's folder, `store` where the
/// sent copies go (`send_file`'s).
pub struct MakeSheet {
    root: PathBuf,
    store: PathBuf,
}

impl MakeSheet {
    pub fn new(root: impl Into<PathBuf>, store: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            store: store.into(),
        }
    }
}

#[async_trait::async_trait]
impl Tool for MakeSheet {
    fn def(&self) -> ToolDef {
        ToolDef {
            name: NAME.into(),
            description: "Make a spreadsheet file — .xlsx, .csv or .tsv — from rows you give, \
                 and hand it to the user: it shows in your reply as a table they can sort, with \
                 the real file to open. Use it whenever they ask for a spreadsheet, a table as a \
                 file, or an export; no package or script is needed. An .xlsx gets a bold frozen \
                 header row, sized columns and one tab per sheet; numbers stay numbers, true/false \
                 are booleans, a string starting with = is a formula in an .xlsx only (e.g. \"=SUM(B2:B9)\"; in a \
                 .csv or .tsv it stays text), null is a blank cell. The path is relative to this chat's folder; an existing file is \
                 kept unless replace is true."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Where to write it, relative to this chat's folder, ending in .xlsx, .csv or .tsv."
                    },
                    "rows": {
                        "type": "array",
                        "items": {"type": "array", "items": {}},
                        "description": "One sheet: rows of cells, header row first."
                    },
                    "sheets": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": {"type": "string"},
                                "rows": {"type": "array", "items": {"type": "array", "items": {}}}
                            },
                            "required": ["rows"]
                        },
                        "description": "Several tabs (.xlsx only), instead of rows: each a name and its rows, header first."
                    },
                    "caption": {
                        "type": "string",
                        "description": "Optional: a few words shown with the sheet, such as what it is."
                    },
                    "replace": {
                        "type": "boolean",
                        "description": "Write over an existing file at path. Default false."
                    }
                },
                "required": ["path"]
            }),
        }
    }

    fn effect(&self) -> Effect {
        Effect::Mutating
    }

    async fn call(&self, input: Value, _cancel: &CancellationToken) -> Result<String, String> {
        let arg = path_arg(&input)?;
        let sheets = sheets_of(&input)?;
        let caption = input["caption"].as_str().map(String::from);
        let replace = input["replace"].as_bool().unwrap_or(false);
        let (root, store) = (self.root.clone(), self.store.clone());
        blocking(move || {
            make(&root, &store, &arg, &sheets, replace, caption)
                .map(|s| result_text(&arg, &sheets, &s))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::test_dir;
    use std::io::Read as _;

    fn setup(name: &str) -> (PathBuf, PathBuf) {
        let base = test_dir(&format!("make-sheet-{name}"));
        let root = base.join("chat");
        let store = base.join("store");
        std::fs::create_dir_all(&root).unwrap();
        (root, store)
    }

    fn part(bytes: &[u8], name: &str) -> String {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut s = String::new();
        z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    }

    fn one(rows: Value) -> Vec<Sheet> {
        sheets_of(&json!({ "rows": rows })).unwrap()
    }

    /// 1308: the 1263 screenshot's job — a formatted xlsx — in one call,
    /// with nothing installed, and handed over with send_file's marker.
    #[test]
    fn an_xlsx_is_written_in_the_folder_and_sent() {
        let (root, store) = setup("xlsx");
        let sheets = one(json!([
            ["Item", "Cost", "Paid"],
            ["Rent & power", 1200, true],
            ["Food", 310.5, false],
            ["Total", "=SUM(B2:B3)", null]
        ]));
        let sent = make(&root, &store, "out/budget.xlsx", &sheets, false, None).unwrap();
        assert_eq!(sent.name, "budget.xlsx");
        let bytes = std::fs::read(root.join("out/budget.xlsx")).unwrap();
        assert_eq!(std::fs::read(&sent.path).unwrap(), bytes, "the sent copy");
        let ws = part(&bytes, "xl/worksheets/sheet1.xml");
        assert!(ws.contains(r#"<c r="B2"><v>1200</v></c>"#), "{ws}");
        assert!(ws.contains(r#"<c r="B3"><v>310.5</v></c>"#), "{ws}");
        assert!(ws.contains(r#"<c r="C2" t="b"><v>1</v></c>"#), "{ws}");
        assert!(ws.contains(r#"<c r="B4"><f>SUM(B2:B3)</f></c>"#), "{ws}");
        assert!(!ws.contains(r#"r="C4""#), "null is blank: {ws}");
        assert!(
            ws.contains(r#"<c r="A1" s="1" t="s">"#),
            "bold header: {ws}"
        );
        assert!(ws.contains(r#"state="frozen""#), "{ws}");
        let sst = part(&bytes, "xl/sharedStrings.xml");
        assert!(sst.contains("<si><t>Rent &amp; power</t></si>"), "{sst}");
        assert!(part(&bytes, "xl/workbook.xml").contains("fullCalcOnLoad"));
        let text = result_text("out/budget.xlsx", &sheets, &sent);
        assert_eq!(send_file::parse_marker(&text), Some(sent));
        assert!(text.starts_with("Wrote \"out/budget.xlsx\" (1 sheet, 4 rows"));
    }

    #[test]
    fn several_tabs_get_safe_unique_names() {
        let (root, store) = setup("tabs");
        let input = json!({ "sheets": [
            {"name": "Q4: totals/2026", "rows": [["a"], [1]]},
            {"name": "q4  totals 2026", "rows": [["b"]]},
            {"rows": [["c"]]},
        ]});
        let sheets = sheets_of(&input).unwrap();
        make(&root, &store, "q.xlsx", &sheets, false, None).unwrap();
        let wb = part(
            &std::fs::read(root.join("q.xlsx")).unwrap(),
            "xl/workbook.xml",
        );
        assert!(wb.contains(r#"name="Q4  totals 2026""#), "{wb}");
        assert!(wb.contains(r#"name="q4  totals 2026 (2)""#), "{wb}");
        assert!(wb.contains(r#"name="Sheet3""#), "{wb}");
        let long = tab_names(&[Sheet {
            name: "x".repeat(40),
            rows: vec![],
        }]);
        assert_eq!(long[0].chars().count(), 31);
    }

    #[test]
    fn a_csv_is_quoted_and_a_tsv_flattened() {
        let (root, store) = setup("csv");
        let rows = json!([
            ["name", "note"],
            ["Ana", "says \"hi\", twice"],
            ["Bo", "line\nbreak"]
        ]);
        make(&root, &store, "p.csv", &one(rows.clone()), false, None).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("p.csv")).unwrap(),
            "name,note\r\nAna,\"says \"\"hi\"\", twice\"\r\nBo,\"line\nbreak\"\r\n"
        );
        make(&root, &store, "p.tsv", &one(rows), false, None).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("p.tsv")).unwrap(),
            "name\tnote\r\nAna\tsays \"hi\", twice\r\nBo\tline break\r\n"
        );
        let rows = json!([["=1+1", "+x", "-y", "@z", -5, "ok"]]);
        make(&root, &store, "f.csv", &one(rows), false, None).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("f.csv")).unwrap(),
            "'=1+1,'+x,'-y,'@z,-5,ok\r\n"
        );
        let err = make(
            &root,
            &store,
            "two.csv",
            &sheets_of(&json!({"sheets": [{"rows": []}, {"rows": []}]})).unwrap(),
            false,
            None,
        )
        .unwrap_err();
        assert!(
            err.contains("Name the file .xlsx for several tabs"),
            "{err}"
        );
    }

    #[test]
    fn an_existing_file_is_kept_unless_replace() {
        let (root, store) = setup("replace");
        std::fs::write(root.join("mine.csv"), b"his edits").unwrap();
        let err = make(&root, &store, "mine.csv", &one(json!([["a"]])), false, None).unwrap_err();
        assert!(err.contains("already exists"), "{err}");
        assert_eq!(std::fs::read(root.join("mine.csv")).unwrap(), b"his edits");
        make(&root, &store, "mine.csv", &one(json!([["a"]])), true, None).unwrap();
        assert_eq!(std::fs::read(root.join("mine.csv")).unwrap(), b"a\r\n");
    }

    #[test]
    fn paths_outside_the_folder_and_wrong_kinds_are_refused() {
        let (root, store) = setup("outside");
        for arg in ["../x.csv", "/tmp/x.csv"] {
            let err = make(&root, &store, arg, &one(json!([["a"]])), false, None).unwrap_err();
            assert!(err.contains("outside this chat's folder"), "{arg}: {err}");
        }
        let err = make(
            &root,
            &store,
            "x.numbers",
            &one(json!([["a"]])),
            false,
            None,
        )
        .unwrap_err();
        assert!(err.contains("does not end in .xlsx"), "{err}");
        assert!(!store.exists(), "nothing was sent");
        #[cfg(unix)]
        {
            let base = root.parent().unwrap().to_path_buf();
            std::fs::create_dir_all(base.join("elsewhere")).unwrap();
            std::os::unix::fs::symlink(base.join("elsewhere"), root.join("link")).unwrap();
            let err = make(
                &root,
                &store,
                "link/x.csv",
                &one(json!([["a"]])),
                false,
                None,
            )
            .unwrap_err();
            assert!(err.contains("outside"), "{err}");
            assert!(!base.join("elsewhere/x.csv").exists());
        }
    }

    #[test]
    fn bad_rows_say_what_shape_is_wanted() {
        assert!(
            sheets_of(&json!({}))
                .unwrap_err()
                .contains("missing required argument: rows")
        );
        assert!(
            sheets_of(&json!({"rows": [1, 2]}))
                .unwrap_err()
                .contains("rows[0] is not an array")
        );
        assert!(
            sheets_of(&json!({"sheets": []}))
                .unwrap_err()
                .contains("sheets is empty")
        );
    }

    #[tokio::test]
    async fn the_tool_writes_and_answers_with_the_marker() {
        let (root, store) = setup("tool");
        let tool = MakeSheet::new(&root, &store);
        assert_eq!(tool.effect(), Effect::Mutating);
        let ok = tool
            .call(
                json!({"path": "t.xlsx", "rows": [["a", "b"], [1, 2]], "caption": "test"}),
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        let sent = send_file::parse_marker(&ok).unwrap();
        assert_eq!(sent.caption.as_deref(), Some("test"));
        assert!(root.join("t.xlsx").is_file());
    }
}
