//! Interactive terminal tool for managing the typing-test sentences.
//! Run with:  cargo run --bin sentence_manager

use reflex_arena::db::{db_path, Database};
use std::io::{self, Write};

const MIN_LEN: usize = 20;
const MAX_LEN: usize = 200;

fn prompt(msg: &str) -> Option<String> {
    print!("{msg}");
    io::stdout().flush().ok();
    let mut buf = String::new();
    match io::stdin().read_line(&mut buf) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(buf.trim().to_string()),
    }
}

/// Normalise whitespace and make sure the sentence is typable on a normal keyboard.
fn clean_sentence(raw: &str) -> Result<String, String> {
    let s = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() < MIN_LEN {
        return Err(format!("too short (minimum {MIN_LEN} characters)"));
    }
    if s.chars().count() > MAX_LEN {
        return Err(format!("too long (maximum {MAX_LEN} characters)"));
    }
    if let Some(bad) = s.chars().find(|c| !(' '..='~').contains(c)) {
        return Err(format!(
            "contains '{bad}', which is hard to type - use plain ASCII characters only"
        ));
    }
    Ok(s)
}

fn describe(e: &rusqlite::Error) -> String {
    match e {
        rusqlite::Error::SqliteFailure(err, _)
            if err.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            "that sentence already exists".to_string()
        }
        other => other.to_string(),
    }
}

fn list(db: &Database, filter: Option<&str>) {
    match db.list_sentences() {
        Ok(items) => {
            let needle = filter.map(|f| f.to_lowercase());
            let mut shown = 0;
            for s in &items {
                if let Some(n) = &needle {
                    if !s.text.to_lowercase().contains(n) {
                        continue;
                    }
                }
                println!("  [{:>3}] ({:>3} chars) {}", s.id, s.text.chars().count(), s.text);
                shown += 1;
            }
            println!("  -- {shown} shown, {} total", items.len());
        }
        Err(e) => println!("  Error: {e}"),
    }
}

fn ask_id(msg: &str) -> Option<i64> {
    let raw = prompt(msg)?;
    match raw.parse::<i64>() {
        Ok(id) => Some(id),
        Err(_) => {
            println!("  Not a valid id.");
            None
        }
    }
}

fn add(db: &Database) {
    let Some(raw) = prompt("  New sentence (empty to cancel): ") else { return };
    if raw.is_empty() {
        return;
    }
    match clean_sentence(&raw) {
        Ok(s) => match db.add_sentence(&s) {
            Ok(id) => println!("  Added as #{id}."),
            Err(e) => println!("  Could not save: {}", describe(&e)),
        },
        Err(why) => println!("  Rejected: {why}."),
    }
}

fn edit(db: &Database) {
    let Some(id) = ask_id("  Id to edit: ") else { return };
    match db.get_sentence(id) {
        Ok(Some(s)) => {
            println!("  Current: {}", s.text);
            let Some(raw) = prompt("  New text (empty to cancel): ") else { return };
            if raw.is_empty() {
                println!("  Cancelled.");
                return;
            }
            match clean_sentence(&raw) {
                Ok(new_text) => match db.update_sentence(id, &new_text) {
                    Ok(_) => println!("  Updated #{id}."),
                    Err(e) => println!("  Could not save: {}", describe(&e)),
                },
                Err(why) => println!("  Rejected: {why}."),
            }
        }
        Ok(None) => println!("  No sentence with id {id}."),
        Err(e) => println!("  Error: {e}"),
    }
}

fn delete(db: &Database) {
    let Some(id) = ask_id("  Id to delete: ") else { return };
    match db.get_sentence(id) {
        Ok(Some(s)) => {
            println!("  {}", s.text);
            let sure = prompt("  Delete this sentence? (y/N): ").unwrap_or_default();
            if sure.eq_ignore_ascii_case("y") {
                match db.delete_sentence(id) {
                    Ok(_) => println!("  Deleted."),
                    Err(e) => println!("  Error: {e}"),
                }
            } else {
                println!("  Kept.");
            }
        }
        Ok(None) => println!("  No sentence with id {id}."),
        Err(e) => println!("  Error: {e}"),
    }
}

fn import(db: &Database) {
    let Some(path) = prompt("  Text file path (one sentence per line): ") else { return };
    if path.is_empty() {
        return;
    }
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(e) => {
            println!("  Could not read file: {e}");
            return;
        }
    };
    let (mut added, mut skipped) = (0, 0);
    for (n, line) in content.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match clean_sentence(line) {
            Ok(s) => match db.add_sentence(&s) {
                Ok(_) => added += 1,
                Err(e) => {
                    skipped += 1;
                    println!("  line {}: {}", n + 1, describe(&e));
                }
            },
            Err(why) => {
                skipped += 1;
                println!("  line {}: {why}", n + 1);
            }
        }
    }
    println!("  Imported {added}, skipped {skipped}.");
}

fn main() {
    let db = match Database::open() {
        Ok(db) => db,
        Err(e) => {
            eprintln!("Could not open database: {e}");
            return;
        }
    };

    println!("=== Reflex Arena - Sentence Manager ===");
    println!("Database: {}", db_path());

    loop {
        let count = db.list_sentences().map(|v| v.len()).unwrap_or(0);
        println!();
        println!("Sentences in database: {count}");
        println!("  1) List all        4) Delete");
        println!("  2) Add             5) Import from text file");
        println!("  3) Edit            6) Search");
        println!("  0) Quit");
        let Some(choice) = prompt("> ") else { break };
        match choice.as_str() {
            "1" => list(&db, None),
            "2" => add(&db),
            "3" => edit(&db),
            "4" => delete(&db),
            "5" => import(&db),
            "6" => {
                if let Some(q) = prompt("  Search for: ") {
                    list(&db, Some(&q));
                }
            }
            "0" | "q" | "Q" => break,
            _ => println!("  Unknown option."),
        }
    }
    println!("Bye!");
}
