use crate::models::as_str;
use serde_json::Value;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn col_letter(mut idx: usize) -> String {
    let mut out = Vec::new();
    while idx > 0 {
        let rem = (idx - 1) % 26;
        idx = (idx - 1) / 26;
        out.push((b'A' + rem as u8) as char);
    }
    out.into_iter().rev().collect()
}

fn xml_esc(val: &str) -> String {
    let mut out = String::with_capacity(val.len());
    for c in val.chars() {
        let code = c as u32;
        if code <= 0x08 || code == 0x0B || code == 0x0C || (0x0E..=0x1F).contains(&code) {
            continue;
        }
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

fn is_numeric_string(s: &str) -> bool {
    if s.is_empty() || s.len() > 12 {
        return false;
    }
    let body = s.strip_prefix('-').unwrap_or(s);
    if body.is_empty() {
        return false;
    }
    let mut parts = body.split('.');
    let int_part = match parts.next() {
        Some(p) if !p.is_empty() => p,
        _ => return false,
    };
    if !(int_part == "0" || (!int_part.starts_with('0') && int_part.chars().all(|c| c.is_ascii_digit()))) {
        return false;
    }
    match parts.next() {
        None => true,
        Some(frac) => !frac.is_empty() && frac.chars().all(|c| c.is_ascii_digit()) && parts.next().is_none(),
    }
}

fn val_to_cell(v: Option<&Value>) -> CellVal {
    match v {
        None | Some(Value::Null) => CellVal::Str(String::new()),
        Some(Value::Bool(b)) => CellVal::Bool(*b),
        Some(Value::Number(n)) => CellVal::Num(n.to_string()),
        Some(Value::String(s)) => CellVal::Str(s.clone()),
        Some(other) => CellVal::Str(other.to_string()),
    }
}

enum CellVal {
    Str(String),
    Bool(bool),
    Num(String),
}

impl CellVal {
    fn display_len(&self) -> usize {
        match self {
            CellVal::Str(s) => s.chars().count(),
            CellVal::Bool(true) => 4,
            CellVal::Bool(false) => 5,
            CellVal::Num(n) => n.len(),
        }
    }
}

fn sheet_xml(header: &[&str], rows: &[Vec<CellVal>]) -> String {
    let ncols = header.len().max(1);
    let last_col = col_letter(ncols);
    let last_row = (rows.len() + 1).max(1);

    let mut widths: Vec<usize> = header
        .iter()
        .map(|h| (h.len() + 4).clamp(10, 46))
        .collect();
    for r in rows {
        for (ci, cell) in r.iter().enumerate().take(header.len()) {
            let w = (cell.display_len() + 3).min(46);
            if w > widths[ci] {
                widths[ci] = w;
            }
        }
    }

    let mut cols_xml = String::new();
    for (i, w) in widths.iter().enumerate() {
        cols_xml.push_str(&format!(
            r#"<col min="{}" max="{}" width="{}" customWidth="1"/>"#,
            i + 1,
            i + 1,
            w
        ));
    }

    let mut body = String::new();
    // Header row
    body.push_str(r#"<row r="1" ht="22" customHeight="1">"#);
    for (ci, h) in header.iter().enumerate() {
        let r = format!("{}1", col_letter(ci + 1));
        body.push_str(&format!(
            r#"<c r="{}" t="inlineStr" s="1"><is><t>{}</t></is></c>"#,
            r,
            xml_esc(h)
        ));
    }
    body.push_str("</row>");

    for (ri, row) in rows.iter().enumerate() {
        let row_num = ri + 2;
        body.push_str(&format!(r#"<row r="{}">"#, row_num));
        for (ci, h) in header.iter().enumerate() {
            let r = format!("{}{}", col_letter(ci + 1), row_num);
            let cell = row.get(ci);
            match cell {
                Some(CellVal::Bool(b)) => {
                    body.push_str(&format!(
                        r#"<c r="{}" t="inlineStr"><is><t>{}</t></is></c>"#,
                        r,
                        if *b { "TRUE" } else { "FALSE" }
                    ));
                }
                Some(CellVal::Num(n)) => {
                    body.push_str(&format!(r#"<c r="{}" t="n"><v>{}</v></c>"#, r, n));
                }
                Some(CellVal::Str(s)) => {
                    let hl = h.to_lowercase();
                    let keep_str = hl.ends_with("id") || hl.ends_with("year") || hl.ends_with("date");
                    if !keep_str && is_numeric_string(s) {
                        body.push_str(&format!(r#"<c r="{}" t="n"><v>{}</v></c>"#, r, s));
                    } else {
                        let space = if s != s.trim() || s.contains('\n') {
                            r#" xml:space="preserve""#
                        } else {
                            ""
                        };
                        body.push_str(&format!(
                            r#"<c r="{}" t="inlineStr"><is><t{}>{}</t></is></c>"#,
                            r,
                            space,
                            xml_esc(s)
                        ));
                    }
                }
                None => {
                    body.push_str(&format!(r#"<c r="{}" t="inlineStr"><is><t></t></is></c>"#, r));
                }
            }
        }
        body.push_str("</row>");
    }

    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols>{}</cols><sheetData>{}</sheetData><autoFilter ref="A1:{}{}"/></worksheet>"#,
        cols_xml, body, last_col, last_row
    )
}

fn sanitize_sheet_name(raw: &str, used: &mut HashSet<String>) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '[' | ']' | ':' | '*' | '?' | '/' | '\\' => ' ',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim();
    let base: String = if trimmed.is_empty() {
        "Sheet".to_string()
    } else {
        trimmed.chars().take(31).collect()
    };
    let mut name = base.clone();
    let mut n = 2usize;
    while used.contains(&name.to_lowercase()) {
        let suffix = format!(" ({n})");
        let keep = 31usize.saturating_sub(suffix.len());
        name = format!("{}{}", base.chars().take(keep).collect::<String>(), suffix);
        n += 1;
    }
    used.insert(name.to_lowercase());
    name
}

fn arr<'a>(store: &'a Value, key: &str) -> &'a [Value] {
    store
        .get(key)
        .and_then(|v| v.as_array())
        .map(|a| a.as_slice())
        .unwrap_or(&[])
}

fn truthy(v: &Value, key: &str) -> CellVal {
    CellVal::Bool(crate::models::as_bool(v, key))
}

fn str_cell(v: &Value, key: &str) -> CellVal {
    val_to_cell(v.get(key))
}

fn str_cell_fallback(v: &Value, k1: &str, k2: &str) -> CellVal {
    let s = as_str(v, k1);
    if !s.is_empty() {
        CellVal::Str(s.to_string())
    } else {
        val_to_cell(v.get(k2))
    }
}

pub fn write_profile_workbook(out_path: &Path, store: &Value) -> Result<String, String> {
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create dir failed: {e}"))?;
    }

    let inc_header = vec![
        "Date received", "Bank / Portal", "Income category", "Amount",
        "Tax form", "Tax year", "Status", "Notes", "Entry ID",
        "Source account ID", "Expected Date", "Counted Income",
        "Transaction ID", "Origin",
    ];
    let map_inc = |tab: &str| -> Vec<Vec<CellVal>> {
        arr(store, "incomeEntries")
            .iter()
            .filter(|e| e.is_object() && as_str(e, "tab") == tab)
            .map(|e| {
                vec![
                    str_cell(e, "receivedDate"),
                    str_cell(e, "bank"),
                    str_cell(e, "category"),
                    val_to_cell(e.get("amount")),
                    {
                        let tf = as_str(e, "taxForm");
                        CellVal::Str(if tf.is_empty() { "Unknown" } else { tf }.to_string())
                    },
                    str_cell(e, "taxYear"),
                    str_cell(e, "status"),
                    str_cell(e, "notes"),
                    str_cell(e, "id"),
                    str_cell(e, "accountId"),
                    str_cell(e, "expectedDate"),
                    val_to_cell(e.get("countedIncome")),
                    str_cell(e, "transactionId"),
                    str_cell(e, "origin"),
                ]
            })
            .collect()
    };

    let sheets: Vec<(&str, Vec<&str>, Vec<Vec<CellVal>>)> = vec![
        (
            "Account History",
            vec![
                "Account ID", "Account Name", "Bank", "Account Type", "Open Date",
                "Planned Close Date", "Actual Close Date", "Status", "Bonus Amount",
                "Fee Requirement", "Re-eligible?", "Wait Days", "Re-eligible Date",
                "Re-eligibility Mode", "ChexSystems?", "EWS?", "Notes",
            ],
            arr(store, "accounts")
                .iter()
                .filter(|a| a.is_object())
                .map(|a| {
                    vec![
                        str_cell(a, "id"),
                        str_cell(a, "accountName"),
                        str_cell(a, "bank"),
                        str_cell(a, "type"),
                        str_cell(a, "openDate"),
                        str_cell(a, "closeDate"),
                        str_cell(a, "actualCloseDate"),
                        {
                            let st = as_str(a, "status");
                            CellVal::Str(if st.is_empty() { "active" } else { st }.to_string())
                        },
                        str_cell_fallback(a, "promoBonus", "bonusAmount"),
                        str_cell(a, "feeRequirement"),
                        truthy(a, "reEligible"),
                        val_to_cell(a.get("reEligibleWaitDays")),
                        str_cell(a, "reEligibleDate"),
                        {
                            let m = as_str(a, "reEligibleMode");
                            CellVal::Str(if m.is_empty() { "days" } else { m }.to_string())
                        },
                        truthy(a, "usesChexSystems"),
                        truthy(a, "usesEWS"),
                        str_cell(a, "notes"),
                    ]
                })
                .collect(),
        ),
        ("Bonuses & Referrals", inc_header.clone(), map_inc("Bonuses & Referrals")),
        ("Interest & Rewards", inc_header, map_inc("Interest & Rewards")),
        (
            "Income Archive",
            vec![
                "Deleted At", "Tab", "Date received", "Bank / Portal", "Income category",
                "Amount", "Tax form", "Tax year", "Status", "Notes", "Entry ID",
                "Source account ID", "Expected Date",
            ],
            arr(store, "incomeArchive")
                .iter()
                .filter(|e| e.is_object())
                .map(|e| {
                    vec![
                        str_cell(e, "deletedAt"),
                        str_cell(e, "tab"),
                        str_cell(e, "receivedDate"),
                        str_cell(e, "bank"),
                        str_cell(e, "category"),
                        val_to_cell(e.get("amount")),
                        {
                            let tf = as_str(e, "taxForm");
                            CellVal::Str(if tf.is_empty() { "Unknown" } else { tf }.to_string())
                        },
                        str_cell(e, "taxYear"),
                        str_cell(e, "status"),
                        str_cell(e, "notes"),
                        str_cell(e, "id"),
                        str_cell(e, "accountId"),
                        str_cell(e, "expectedDate"),
                    ]
                })
                .collect(),
        ),
        (
            "Portal Offers",
            vec![
                "Portal Offer ID", "Portal", "Bank Offer", "Linked Account ID",
                "Offer Amount", "Offer Status", "Started Date", "Expected Date",
                "Received Date", "Income Category", "Tax Form", "Terms", "Notes", "Offer URL",
            ],
            arr(store, "portalOffers")
                .iter()
                .filter(|p| p.is_object())
                .map(|p| {
                    vec![
                        str_cell(p, "id"),
                        str_cell(p, "portal"),
                        str_cell(p, "bankOffer"),
                        str_cell(p, "accountId"),
                        val_to_cell(p.get("amount")),
                        str_cell(p, "status"),
                        str_cell(p, "startedDate"),
                        str_cell(p, "expectedDate"),
                        str_cell(p, "receivedDate"),
                        str_cell(p, "category"),
                        str_cell(p, "taxForm"),
                        str_cell(p, "terms"),
                        str_cell(p, "notes"),
                        str_cell(p, "url"),
                    ]
                })
                .collect(),
        ),
        (
            "Transactions",
            vec![
                "Transaction ID", "Date", "Account ID", "Account / Bank", "Type",
                "Amount", "Description", "Counts as DD?", "Counts for Fee?", "Notes",
            ],
            arr(store, "transactions")
                .iter()
                .filter(|t| t.is_object())
                .map(|t| {
                    let is_dd = crate::models::as_bool(t, "countsAsDD")
                        || crate::models::as_bool(t, "isDirectDeposit")
                        || matches!(as_str(t, "type"), "Direct Deposit" | "Fake DD" | "Real DD");
                    let is_fee = crate::models::as_bool(t, "countsForFee")
                        || matches!(as_str(t, "type"), "Deposit" | "Direct Deposit" | "Fake DD" | "Real DD");
                    vec![
                        str_cell(t, "id"),
                        str_cell(t, "date"),
                        str_cell(t, "accountId"),
                        str_cell_fallback(t, "accountName", "bank"),
                        str_cell(t, "type"),
                        val_to_cell(t.get("amount")),
                        str_cell(t, "description"),
                        CellVal::Bool(is_dd),
                        CellVal::Bool(is_fee),
                        str_cell(t, "notes"),
                    ]
                })
                .collect(),
        ),
        (
            "Planned Transfers",
            vec![
                "Transfer ID", "From", "To", "Amount", "Day / Frequency",
                "Start Date", "End Date", "Status", "Notes",
            ],
            arr(store, "monthlyTransfers")
                .iter()
                .filter(|m| m.is_object())
                .map(|m| {
                    vec![
                        str_cell(m, "id"),
                        str_cell_fallback(m, "fromAccount", "from"),
                        str_cell_fallback(m, "toAccount", "toName"),
                        val_to_cell(m.get("amount")),
                        str_cell_fallback(m, "range", "frequency"),
                        str_cell(m, "startDate"),
                        str_cell_fallback(m, "exactDate", "endDate"),
                        {
                            let s = as_str(m, "status");
                            CellVal::Str(if s.is_empty() { "active" } else { s }.to_string())
                        },
                        str_cell_fallback(m, "notes", "description"),
                    ]
                })
                .collect(),
        ),
        (
            "Bonus Planning",
            vec!["Plan ID", "Bank", "Bonus Amount", "Open Date", "Close Date", "Status", "Notes"],
            arr(store, "planningEntries")
                .iter()
                .filter(|pl| pl.is_object())
                .map(|pl| {
                    vec![
                        str_cell(pl, "id"),
                        str_cell_fallback(pl, "bank", "accountName"),
                        val_to_cell(pl.get("bonusAmount").or_else(|| pl.get("amount"))),
                        str_cell_fallback(pl, "openDate", "plannedOpenDate"),
                        str_cell_fallback(pl, "closeDate", "plannedCloseDate"),
                        str_cell(pl, "status"),
                        str_cell(pl, "notes"),
                    ]
                })
                .collect(),
        ),
    ];

    let mut used = HashSet::new();
    let safe_names: Vec<String> = sheets
        .iter()
        .map(|(n, _, _)| sanitize_sheet_name(n, &mut used))
        .collect();

    let mut content_types = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#,
    );
    for i in 1..=safe_names.len() {
        content_types.push_str(&format!(
            r#"<Override PartName="/xl/worksheets/sheet{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
        ));
    }
    content_types.push_str("</Types>");

    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;

    let mut wb_sheets = String::new();
    let mut wb_rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    for (idx, name) in safe_names.iter().enumerate() {
        let i = idx + 1;
        wb_sheets.push_str(&format!(
            r#"<sheet name="{}" sheetId="{i}" r:id="rId{i}"/>"#,
            xml_esc(name)
        ));
        wb_rels.push_str(&format!(
            r#"<Relationship Id="rId{i}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{i}.xml"/>"#
        ));
    }
    wb_rels.push_str(&format!(
        r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#,
        safe_names.len() + 1
    ));

    let workbook_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>{wb_sheets}</sheets></workbook>"#
    );

    let styles_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><color rgb="FFFFFFFF"/><name val="Calibri"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FF1F2937"/><bgColor indexed="64"/></patternFill></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="2" borderId="0" xfId="0" applyFont="1" applyFill="1" applyAlignment="1"><alignment vertical="center"/></xf></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#;

    let tmp_path = out_path.with_extension("xlsx.tmp");
    let file = File::create(&tmp_path).map_err(|e| format!("create tmp xlsx failed: {e}"))?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("[Content_Types].xml", opts).map_err(|e| e.to_string())?;
    zip.write_all(content_types.as_bytes()).map_err(|e| e.to_string())?;
    zip.start_file("_rels/.rels", opts).map_err(|e| e.to_string())?;
    zip.write_all(root_rels.as_bytes()).map_err(|e| e.to_string())?;
    zip.start_file("xl/workbook.xml", opts).map_err(|e| e.to_string())?;
    zip.write_all(workbook_xml.as_bytes()).map_err(|e| e.to_string())?;
    zip.start_file("xl/_rels/workbook.xml.rels", opts).map_err(|e| e.to_string())?;
    zip.write_all(wb_rels.as_bytes()).map_err(|e| e.to_string())?;
    zip.start_file("xl/styles.xml", opts).map_err(|e| e.to_string())?;
    zip.write_all(styles_xml.as_bytes()).map_err(|e| e.to_string())?;

    for (idx, (_name, header, rows)) in sheets.iter().enumerate() {
        let xml = sheet_xml(header, rows);
        zip.start_file(format!("xl/worksheets/sheet{}.xml", idx + 1), opts)
            .map_err(|e| e.to_string())?;
        zip.write_all(xml.as_bytes()).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    fs::rename(&tmp_path, out_path).map_err(|e| format!("rename xlsx failed: {e}"))?;
    Ok(out_path.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn writes_valid_8_tab_xlsx() {
        let tmp = std::env::temp_dir().join("bonusvault_test_wb.xlsx");
        let store = json!({
            "accounts": [{"id": "a1", "accountName": "Test Bank 20260101", "bank": "Test Bank", "promoBonus": 300, "status": "active"}],
            "incomeEntries": [{"id": "i1", "tab": "Bonuses & Referrals", "bank": "Test Bank", "amount": 300, "status": "Received", "taxYear": 2026}],
            "incomeArchive": [],
            "portalOffers": [],
            "transactions": [],
            "monthlyTransfers": [],
            "planningEntries": []
        });
        let p = write_profile_workbook(&tmp, &store).unwrap();
        assert!(Path::new(&p).exists());
        assert!(fs::metadata(&p).unwrap().len() > 1000);
        let _ = fs::remove_file(&p);
    }
}
