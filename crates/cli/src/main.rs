//! index CLI: build a snapshot, search it, inspect it.
//!
//! This is the working surface until the UI exists: same core, no window.

use anyhow::{bail, Result};
use std::path::PathBuf;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("build") => build(&args[1..]),
        Some("search") => search(&args[1..]),
        Some("similars") => similars(&args[1..]),
        Some("stats") => stats(&args[1..]),
        Some("delta") => delta(&args[1..]),
        Some("apply") => apply(&args[1..]),
        _ => {
            eprintln!(
                "index <command>\n\n\
                 commands:\n\
                 \x20 build --source <eg_drugs.sqlite> --out <snapshot.db> [--karem <csv>]\n\
                 \x20 search <query> [--db <snapshot.db>] [--limit <n>] [--json]\n\
                 \x20 similars <drug_id> [--db <snapshot.db>] [--limit <n>]\n\
                 \x20 stats [--db <snapshot.db>]"
            );
            Ok(())
        }
    }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn positional(args: &[String]) -> Option<String> {
    args.iter().find(|a| !a.starts_with("--")).cloned()
}

fn db_path(args: &[String]) -> PathBuf {
    flag(args, "--db")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("data/snapshot.db"))
}

fn build(args: &[String]) -> Result<()> {
    let Some(source) = flag(args, "--source") else {
        bail!("build needs --source <eg_drugs.sqlite>");
    };
    let Some(out) = flag(args, "--out") else {
        bail!("build needs --out <snapshot.db>");
    };
    let karem = flag(args, "--karem").map(PathBuf::from);
    let stats = index_core::build_snapshot(
        &PathBuf::from(source),
        karem.as_deref(),
        &PathBuf::from(&out),
    )?;
    println!("{}", serde_json::to_string_pretty(&stats)?);
    Ok(())
}

fn search(args: &[String]) -> Result<()> {
    let Some(query) = positional(args) else {
        bail!("search needs a query");
    };
    let limit = flag(args, "--limit")
        .and_then(|v| v.parse().ok())
        .unwrap_or(10usize);
    let db = db_path(args);
    let results = index_core::search(&db, &query, limit)?;
    if args.iter().any(|a| a == "--json") {
        println!("{}", serde_json::to_string_pretty(&results)?);
        return Ok(());
    }
    if results.is_empty() {
        println!("no results for: {query}");
        return Ok(());
    }
    println!("{} results for: {query}\n", results.len());
    for d in results {
        let price = d
            .price
            .map(|p| format!("{p:.2} EGP"))
            .unwrap_or_else(|| "no price".into());
        let strength = d.strength.unwrap_or_default();
        println!(
            "{:<34} {:<22} {:<9} {:<12} {}",
            trim(&d.trade_en, 34),
            trim(&d.trade_ar, 22),
            strength,
            price,
            trim(&d.company, 20)
        );
    }
    Ok(())
}

fn similars(args: &[String]) -> Result<()> {
    let Some(id) = positional(args) else {
        bail!("similars needs a drug id");
    };
    let id: i64 = id.parse()?;
    let limit = flag(args, "--limit")
        .and_then(|v| v.parse().ok())
        .unwrap_or(10usize);
    let results = index_core::similars(&db_path(args), id, limit)?;
    for d in results {
        println!(
            "{:<34} {:<22} {:>9} {}",
            trim(&d.trade_en, 34),
            trim(&d.trade_ar, 22),
            d.price.map(|p| format!("{p:.2}")).unwrap_or_default(),
            d.strength.unwrap_or_default()
        );
    }
    Ok(())
}

fn delta(args: &[String]) -> Result<()> {
    let (Some(from), Some(to), Some(out)) =
        (flag(args, "--from"), flag(args, "--to"), flag(args, "--out"))
    else {
        bail!("delta needs --from <old.db> --to <new.db> --out <delta.jsonl>");
    };
    let stats = index_core::write_delta(
        &PathBuf::from(from),
        &PathBuf::from(to),
        &PathBuf::from(out),
    )?;
    println!("{}", serde_json::to_string_pretty(&stats)?);
    Ok(())
}

fn apply(args: &[String]) -> Result<()> {
    let (Some(delta), Some(db)) = (flag(args, "--delta"), flag(args, "--db")) else {
        bail!("apply needs --delta <delta.jsonl> --db <snapshot.db>");
    };
    let stats = index_core::apply_delta(&PathBuf::from(db), &PathBuf::from(delta))?;
    println!("{}", serde_json::to_string_pretty(&stats)?);
    Ok(())
}

fn stats(args: &[String]) -> Result<()> {
    let s = index_core::stats(&db_path(args))?;
    println!("{}", serde_json::to_string_pretty(&s)?);
    Ok(())
}

fn trim(s: &str, n: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= n {
        s.to_string()
    } else {
        chars[..n.saturating_sub(1)].iter().collect::<String>() + "…"
    }
}
