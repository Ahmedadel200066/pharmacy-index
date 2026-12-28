//! index-core: data model, Arabic search normalisation, snapshot building and query.
//!
//! Everything the UI needs lives here. The UI never touches SQL.

use anyhow::{Context, Result};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

// ---------------------------------------------------------------- model

#[derive(Debug, Clone, Serialize)]
pub struct Drug {
    pub id: i64,
    pub trade_en: String,
    pub trade_ar: String,
    pub active: String,
    pub strength: Option<String>,
    pub form: Option<String>,
    pub pack_count: Option<i64>,
    pub strips: Option<i64>,
    pub company: String,
    pub class: String,
    pub route: String,
    pub barcode: String,
    pub price: Option<f64>,
    pub old_price: Option<f64>,
    pub price_changed_at: Option<String>,
    pub price_source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Stats {
    pub drugs: i64,
    pub with_price: i64,
    pub with_barcode: i64,
    pub with_strength: i64,
    pub with_class: i64,
    pub built_at: String,
    pub sources: String,
}

// ---------------------------------------------------------------- Arabic normalisation

/// Normalise Arabic (and Latin) text for search.
///
/// Removes diacritics and tatweel, unifies alef/taa-marbuta/yaa forms, maps
/// Arabic-Indic digits to ASCII, lowercases Latin, strips the definite article
/// from tokens longer than three letters, and collapses everything else to spaces.
pub fn normalize(input: &str) -> String {
    let mut mapped = String::with_capacity(input.len());
    for ch in input.chars() {
        let c = match ch {
            // harakat + tanween + shadda + sukun + superscript alef + tatweel
            '\u{064B}'..='\u{0652}' | '\u{0670}' | '\u{0640}' => continue,
            'أ' | 'إ' | 'آ' | 'ٱ' | 'ا' => 'ا',
            'ة' => 'ه',
            'ى' => 'ي',
            'ؤ' => 'و',
            'ئ' => 'ي',
            '٠'..='٩' => char::from_u32('0' as u32 + (ch as u32 - '٠' as u32)).unwrap_or(ch),
            '۰'..='۹' => char::from_u32('0' as u32 + (ch as u32 - '۰' as u32)).unwrap_or(ch),
            _ => ch,
        };
        if c.is_alphanumeric() {
            for lc in c.to_lowercase() {
                mapped.push(lc);
            }
        } else {
            mapped.push(' ');
        }
    }

    let mut out = String::with_capacity(mapped.len());
    for token in mapped.split_whitespace() {
        let t = if token.chars().count() > 3 {
            token.strip_prefix("ال").unwrap_or(token)
        } else {
            token
        };
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(t);
    }
    out
}

/// The text we index for a drug: trade names, active ingredient and company.
pub fn index_text(trade_ar: &str, trade_en: &str, active: &str, company: &str) -> String {
    normalize(&format!("{trade_ar} {trade_en} {active} {company}"))
}

/// Build an FTS5 query from free text: every token is a prefix term, ANDed.
pub fn fts_query(query: &str) -> String {
    let norm = normalize(query);
    let terms: Vec<String> = norm
        .split_whitespace()
        .map(|t| format!("\"{}\"*", t.replace('"', "")))
        .collect();
    terms.join(" AND ")
}

// ---------------------------------------------------------------- strength / pack parsing

const STRENGTH_UNITS: &[&str] = &["mg", "mcg", "g", "ml", "iu", "gm", "mgs", "microgram"];
const FORM_WORDS: &[&str] = &[
    "tab", "tabs", "tablet", "tablets", "f.c", "f.c.tabs", "cap", "caps", "capsule", "capsules",
    "syrup", "susp", "suspension", "amp", "ampoule", "ampoules", "vial", "vials", "supp",
    "suppository", "cream", "ointment", "drops", "sachet", "sachets", "spray", "gel", "lotion",
];

/// Pull the first "<number><unit>" pair out of a product name, e.g. "concor 10mg 30 f.c. tabs" -> "10 mg".
pub fn parse_strength(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    let cleaned: String = lower
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '.' { c } else { ' ' })
        .collect();
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    for (i, tok) in tokens.iter().enumerate() {
        // "10mg" in one token
        if let Some(split) = tok.find(|c: char| c.is_alphabetic()) {
            let (num, unit) = tok.split_at(split);
            if num.parse::<f64>().is_ok() && STRENGTH_UNITS.contains(&unit) {
                return Some(format!("{} {}", num, unit));
            }
        }
        // "10 mg" across two tokens
        if tok.parse::<f64>().is_ok() {
            if let Some(next) = tokens.get(i + 1) {
                if STRENGTH_UNITS.contains(next) {
                    return Some(format!("{} {}", tok, next));
                }
            }
        }
    }
    None
}

/// Pull the pack count out of a name: the last integer that sits right before a dosage-form word.
pub fn parse_pack(name: &str) -> Option<i64> {
    let lower = name.to_lowercase();
    let cleaned: String = lower
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '.' { c } else { ' ' })
        .collect();
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    let mut found = None;
    for (i, tok) in tokens.iter().enumerate() {
        if let Ok(n) = tok.parse::<i64>() {
            if n > 0 && n < 1000 {
                if let Some(next) = tokens.get(i + 1) {
                    if FORM_WORDS.iter().any(|f| next.starts_with(f)) {
                        found = Some(n);
                    }
                }
            }
        }
    }
    found
}

fn parse_price(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok()
}

// ---------------------------------------------------------------- snapshot build

fn schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        r#"
        PRAGMA journal_mode = WAL;
        CREATE TABLE drugs (
            id INTEGER PRIMARY KEY,
            trade_en TEXT NOT NULL,
            trade_ar TEXT NOT NULL,
            active TEXT NOT NULL DEFAULT '',
            strength TEXT,
            form TEXT,
            pack_count INTEGER,
            strips INTEGER,
            company TEXT NOT NULL DEFAULT '',
            class TEXT NOT NULL DEFAULT '',
            route TEXT NOT NULL DEFAULT '',
            barcode TEXT NOT NULL DEFAULT '',
            norm TEXT NOT NULL
        );
        CREATE TABLE prices (
            drug_id INTEGER NOT NULL,
            price REAL,
            old_price REAL,
            changed_at TEXT,
            source TEXT NOT NULL,
            PRIMARY KEY (drug_id)
        );
        CREATE VIRTUAL TABLE drugs_fts USING fts5(norm, tokenize = "unicode61 remove_diacritics 2");
        CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE INDEX idx_drugs_company ON drugs(company);
        CREATE INDEX idx_drugs_active ON drugs(active);
        CREATE INDEX idx_drugs_barcode ON drugs(barcode);
        "#,
    )?;
    Ok(())
}

/// Read the karem505 CSV: lowercase trade name -> (drug class, route).
fn load_karem(path: &Path) -> Result<HashMap<String, (String, String)>> {
    let mut map = HashMap::new();
    let text = std::fs::read_to_string(path).context("read karem csv")?;
    let mut lines = text.lines();
    lines.next(); // header
    for line in lines {
        let cols = split_csv(line);
        if cols.len() < 7 {
            continue;
        }
        let name = cols[0].trim().to_lowercase();
        if name.is_empty() {
            continue;
        }
        map.insert(name, (cols[4].trim().to_string(), cols[5].trim().to_string()));
    }
    Ok(map)
}

/// Minimal CSV splitter that understands double-quoted fields.
fn split_csv(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for ch in line.chars() {
        match ch {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                out.push(std::mem::take(&mut cur));
            }
            _ => cur.push(ch),
        }
    }
    out.push(cur);
    out
}

/// Build a fresh snapshot database from the eg-drugs SQLite file, optionally
/// enriched with karem505's drug class and route.
pub fn build_snapshot(eg_db: &Path, karem: Option<&Path>, out: &Path) -> Result<Stats> {
    if out.exists() {
        std::fs::remove_file(out)?;
    }
    let enrich = match karem {
        Some(p) => load_karem(p)?,
        None => HashMap::new(),
    };

    let src = Connection::open_with_flags(eg_db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .context("open source db")?;
    let dst = Connection::open(out).context("open target db")?;
    schema(&dst)?;

    let now = chrono_like_now();

    let mut stmt = src.prepare(
        "SELECT id, name, arabic, active, company, price, oldprice, barcode, units, description
         FROM eg_drugs",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1).unwrap_or_default(),
            r.get::<_, String>(2).unwrap_or_default(),
            r.get::<_, String>(3).unwrap_or_default(),
            r.get::<_, String>(4).unwrap_or_default(),
            r.get::<_, String>(5).unwrap_or_default(),
            r.get::<_, String>(6).unwrap_or_default(),
            r.get::<_, String>(7).unwrap_or_default(),
            r.get::<_, String>(8).unwrap_or_default(),
            r.get::<_, String>(9).unwrap_or_default(),
        ))
    })?;

    let tx = dst.unchecked_transaction()?;
    let mut stats = Stats {
        drugs: 0,
        with_price: 0,
        with_barcode: 0,
        with_strength: 0,
        with_class: 0,
        built_at: now.clone(),
        sources: match karem {
            Some(_) => "eg-drugs + karem505".into(),
            None => "eg-drugs".into(),
        },
    };

    for row in rows {
        let (id, name, arabic, active, company, price, oldprice, barcode, units, description) = row?;
        let strength = parse_strength(&name);
        let pack = parse_pack(&name);
        let (class, route) = enrich
            .get(&name.to_lowercase())
            .cloned()
            .unwrap_or((description.clone(), String::new()));
        let norm = index_text(&arabic, &name, &active, &company);

        tx.execute(
            "INSERT INTO drugs (id, trade_en, trade_ar, active, strength, form, pack_count, strips,
                                company, class, route, barcode, norm)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                id,
                name,
                arabic,
                active,
                strength,
                pack,
                units.parse::<i64>().ok(),
                company,
                class,
                route,
                barcode,
                norm
            ],
        )?;
        tx.execute(
            "INSERT INTO drugs_fts (rowid, norm) VALUES (?1, ?2)",
            params![id, norm],
        )?;

        let p = parse_price(&price);
        let op = parse_price(&oldprice);
        tx.execute(
            "INSERT INTO prices (drug_id, price, old_price, changed_at, source)
             VALUES (?1, ?2, ?3, ?4, 'eg-drugs')",
            params![id, p, op, if op.is_some() { Some(now.clone()) } else { None }],
        )?;

        stats.drugs += 1;
        if p.is_some() {
            stats.with_price += 1;
        }
        if !barcode.is_empty() {
            stats.with_barcode += 1;
        }
        if strength.is_some() {
            stats.with_strength += 1;
        }
        if !class.is_empty() {
            stats.with_class += 1;
        }
    }

    for (k, v) in [
        ("built_at", now.as_str()),
        ("drugs", &stats.drugs.to_string()),
        ("sources", stats.sources.as_str()),
    ] {
        tx.execute("INSERT INTO meta (key, value) VALUES (?1, ?2)", params![k, v])?;
    }
    tx.commit()?;
    Ok(stats)
}

fn chrono_like_now() -> String {
    // No chrono dependency: seconds since epoch is enough for a build stamp.
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix:{secs}")
}

// ---------------------------------------------------------------- search

/// Search by trade name (Arabic or Latin), active ingredient or company.
pub fn search(db: &Path, query: &str, limit: usize) -> Result<Vec<Drug>> {
    let conn = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let fts = fts_query(query);
    if fts.is_empty() {
        return Ok(Vec::new());
    }

    let sql = "SELECT d.id, d.trade_en, d.trade_ar, d.active, d.strength, d.form, d.pack_count,
                      d.strips, d.company, d.class, d.route, d.barcode,
                      p.price, p.old_price, p.changed_at, p.source
               FROM drugs_fts f
               JOIN drugs d ON d.id = f.rowid
               LEFT JOIN prices p ON p.drug_id = d.id
               WHERE drugs_fts MATCH ?1
               ORDER BY rank
               LIMIT ?2";
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params![fts, limit as i64], map_drug)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    if !out.is_empty() {
        return Ok(out);
    }

    // Fallback: substring match, for typos the tokenizer cannot reach.
    let needle = format!("%{}%", normalize(query));
    let mut stmt = conn.prepare(
        "SELECT d.id, d.trade_en, d.trade_ar, d.active, d.strength, d.form, d.pack_count,
                d.strips, d.company, d.class, d.route, d.barcode,
                p.price, p.old_price, p.changed_at, p.source
         FROM drugs d LEFT JOIN prices p ON p.drug_id = d.id
         WHERE d.norm LIKE ?1
         ORDER BY length(d.trade_en) ASC
         LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![needle, limit as i64], map_drug)?;
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn map_drug(r: &rusqlite::Row<'_>) -> rusqlite::Result<Drug> {
    Ok(Drug {
        id: r.get(0)?,
        trade_en: r.get(1)?,
        trade_ar: r.get(2)?,
        active: r.get(3)?,
        strength: r.get(4)?,
        form: r.get(5)?,
        pack_count: r.get(6)?,
        strips: r.get(7)?,
        company: r.get(8)?,
        class: r.get(9)?,
        route: r.get(10)?,
        barcode: r.get(11)?,
        price: r.get(12)?,
        old_price: r.get(13)?,
        price_changed_at: r.get(14)?,
        price_source: r.get(15).unwrap_or_default(),
    })
}

/// Every trade name sharing an active ingredient, cheapest first.
pub fn similars(db: &Path, drug_id: i64, limit: usize) -> Result<Vec<Drug>> {
    let conn = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let (active, strength): (String, Option<String>) = conn
        .query_row(
            "SELECT active, strength FROM drugs WHERE id = ?1",
            params![drug_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or_default();
    if active.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT d.id, d.trade_en, d.trade_ar, d.active, d.strength, d.form, d.pack_count,
                d.strips, d.company, d.class, d.route, d.barcode,
                p.price, p.old_price, p.changed_at, p.source
         FROM drugs d LEFT JOIN prices p ON p.drug_id = d.id
         WHERE d.active = ?1 AND d.id != ?2
         ORDER BY (d.strength IS NOT ?4), (p.price IS NULL), p.price ASC
         LIMIT ?3",
    )?;
    let rows = stmt.query_map(params![active, drug_id, limit as i64, strength], map_drug)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn stats(db: &Path) -> Result<Stats> {
    let conn = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let q = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0) };
    let meta = |k: &str| -> String {
        conn.query_row("SELECT value FROM meta WHERE key = ?1", params![k], |r| r.get(0))
            .unwrap_or_default()
    };
    Ok(Stats {
        drugs: q("SELECT count(*) FROM drugs"),
        with_price: q("SELECT count(*) FROM prices WHERE price IS NOT NULL"),
        with_barcode: q("SELECT count(*) FROM drugs WHERE barcode <> ''"),
        with_strength: q("SELECT count(*) FROM drugs WHERE strength IS NOT NULL"),
        with_class: q("SELECT count(*) FROM drugs WHERE class <> ''"),
        built_at: meta("built_at"),
        sources: meta("sources"),
    })
}

// ---------------------------------------------------------------- delta updates

#[derive(Debug, Clone, Serialize)]
pub struct DeltaStats {
    pub upserts: i64,
    pub deletes: i64,
    pub bytes: i64,
}

/// Write a JSONL delta between two snapshots: every drug whose trade name,
/// active ingredient or price changed, plus deletions. This is what the app
/// downloads instead of the whole snapshot.
pub fn write_delta(from: &Path, to: &Path, out: &Path) -> Result<DeltaStats> {
    use std::collections::{HashMap, HashSet};
    use std::io::Write;

    let a = Connection::open_with_flags(from, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let b = Connection::open_with_flags(to, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;

    let mut before: HashMap<i64, (String, String, Option<f64>, Option<f64>)> = HashMap::new();
    {
        let mut st = a.prepare(
            "SELECT d.id, d.trade_en, d.active, p.price, p.old_price
             FROM drugs d LEFT JOIN prices p ON p.drug_id = d.id",
        )?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            before.insert(
                r.get(0)?,
                (
                    r.get(1).unwrap_or_default(),
                    r.get(2).unwrap_or_default(),
                    r.get(3)?,
                    r.get(4)?,
                ),
            );
        }
    }

    let mut file = std::fs::File::create(out)?;
    let mut stats = DeltaStats { upserts: 0, deletes: 0, bytes: 0 };
    let mut seen: HashSet<i64> = HashSet::new();

    {
        let mut st = b.prepare(
            "SELECT d.id, d.trade_en, d.trade_ar, d.active, d.strength, d.company, d.class,
                    d.barcode, p.price, p.old_price
             FROM drugs d LEFT JOIN prices p ON p.drug_id = d.id",
        )?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            seen.insert(id);
            let trade_en: String = r.get(1).unwrap_or_default();
            let active: String = r.get(3).unwrap_or_default();
            let price: Option<f64> = r.get(8)?;
            let old_price: Option<f64> = r.get(9)?;

            let unchanged = before
                .get(&id)
                .map(|(n, a, p, op)| n == &trade_en && a == &active && p == &price && op == &old_price)
                .unwrap_or(false);
            if unchanged {
                continue;
            }

            let rec = serde_json::json!({
                "op": "upsert",
                "id": id,
                "trade_en": trade_en,
                "trade_ar": r.get::<_, String>(2).unwrap_or_default(),
                "active": active,
                "strength": r.get::<_, Option<String>>(4)?,
                "company": r.get::<_, String>(5).unwrap_or_default(),
                "class": r.get::<_, String>(6).unwrap_or_default(),
                "barcode": r.get::<_, String>(7).unwrap_or_default(),
                "price": price,
                "old_price": old_price,
            });
            let line = serde_json::to_string(&rec)?;
            stats.bytes += line.len() as i64 + 1;
            writeln!(file, "{line}")?;
            stats.upserts += 1;
        }
    }

    for id in before.keys() {
        if !seen.contains(id) {
            let line = serde_json::to_string(&serde_json::json!({"op": "delete", "id": id}))?;
            stats.bytes += line.len() as i64 + 1;
            writeln!(file, "{line}")?;
            stats.deletes += 1;
        }
    }
    file.flush()?;
    Ok(stats)
}

/// Apply a JSONL delta to a snapshot in one transaction.
///
/// All-or-nothing: if any line fails to parse or apply, the transaction rolls
/// back and the snapshot stays exactly as it was.
pub fn apply_delta(db: &Path, delta: &Path) -> Result<DeltaStats> {
    let conn = Connection::open(db)?;
    let text = std::fs::read_to_string(delta)?;
    let tx = conn.unchecked_transaction()?;
    let mut stats = DeltaStats { upserts: 0, deletes: 0, bytes: text.len() as i64 };

    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let v: serde_json::Value = serde_json::from_str(line)?;
        match v["op"].as_str().unwrap_or("") {
            "upsert" => {
                let id = v["id"].as_i64().unwrap_or(0);
                let trade_en = v["trade_en"].as_str().unwrap_or("");
                let trade_ar = v["trade_ar"].as_str().unwrap_or("");
                let active = v["active"].as_str().unwrap_or("");
                let company = v["company"].as_str().unwrap_or("");
                let class = v["class"].as_str().unwrap_or("");
                let barcode = v["barcode"].as_str().unwrap_or("");
                let strength = v["strength"].as_str().map(|s| s.to_string());
                let norm = index_text(trade_ar, trade_en, active, company);

                tx.execute(
                    "INSERT INTO drugs (id, trade_en, trade_ar, active, strength, form, pack_count,
                                        strips, company, class, route, barcode, norm)
                     VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL, NULL, ?6, ?7, '', ?8, ?9)
                     ON CONFLICT(id) DO UPDATE SET
                        trade_en = excluded.trade_en, trade_ar = excluded.trade_ar,
                        active = excluded.active, strength = excluded.strength,
                        company = excluded.company, class = excluded.class,
                        barcode = excluded.barcode, norm = excluded.norm",
                    params![id, trade_en, trade_ar, active, strength, company, class, barcode, norm],
                )?;
                tx.execute("DELETE FROM drugs_fts WHERE rowid = ?1", params![id])?;
                tx.execute("INSERT INTO drugs_fts (rowid, norm) VALUES (?1, ?2)", params![id, norm])?;
                tx.execute(
                    "INSERT INTO prices (drug_id, price, old_price, changed_at, source)
                     VALUES (?1, ?2, ?3, ?4, 'delta')
                     ON CONFLICT(drug_id) DO UPDATE SET
                        price = excluded.price, old_price = excluded.old_price,
                        changed_at = excluded.changed_at, source = excluded.source",
                    params![
                        id,
                        v["price"].as_f64(),
                        v["old_price"].as_f64(),
                        Some(chrono_like_now())
                    ],
                )?;
                stats.upserts += 1;
            }
            "delete" => {
                let id = v["id"].as_i64().unwrap_or(0);
                tx.execute("DELETE FROM drugs_fts WHERE rowid = ?1", params![id])?;
                tx.execute("DELETE FROM prices WHERE drug_id = ?1", params![id])?;
                tx.execute("DELETE FROM drugs WHERE id = ?1", params![id])?;
                stats.deletes += 1;
            }
            other => anyhow::bail!("unknown delta op: {other}"),
        }
    }
    tx.commit()?;
    Ok(stats)
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_alef_and_taa_marbuta() {
        assert_eq!(normalize("أوجمنتين"), "اوجمنتين");
        assert_eq!(normalize("إيبوبروفين"), "ايبوبروفين");
        assert_eq!(normalize("قرصة"), "قرصه");
    }

    #[test]
    fn normalises_diacritics_and_digits() {
        assert_eq!(normalize("كُونكُور"), "كونكور");
        assert_eq!(normalize("١٠"), "10");
    }

    #[test]
    fn strips_definite_article_but_keeps_short_words() {
        assert_eq!(normalize("الكونكور"), "كونكور");
        assert_eq!(normalize("الم"), "الم");
    }

    #[test]
    fn builds_fts_prefix_query() {
        assert_eq!(fts_query("كونكور 10"), "\"كونكور\"* AND \"10\"*");
    }

    #[test]
    fn parses_strength_and_pack() {
        assert_eq!(parse_strength("concor 10mg 30 f.c. tabs").as_deref(), Some("10 mg"));
        assert_eq!(parse_strength("panadol extra 500 mg 24 tabs").as_deref(), Some("500 mg"));
        assert_eq!(parse_pack("concor 10mg 30 f.c. tabs"), Some(30));
        assert_eq!(parse_pack("augmentin 1 gm 14 f.c. tabs"), Some(14));
    }

    #[test]
    fn csv_split_handles_quotes() {
        let cols = split_csv("\"A, B\",2,3");
        assert_eq!(cols[0], "A, B");
        assert_eq!(cols.len(), 3);
    }
}
