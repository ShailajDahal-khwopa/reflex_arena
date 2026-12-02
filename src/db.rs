//! SQLite storage: the sentence list for the typing test and the leaderboard.

use rusqlite::{params, Connection, OptionalExtension, Result};
use std::time::Duration;

/// Database file (relative to where you run the program).
/// Override with the REFLEX_ARENA_DB environment variable.
pub fn db_path() -> String {
    std::env::var("REFLEX_ARENA_DB").unwrap_or_else(|_| "reflex_arena.db".to_string())
}

#[derive(Debug, Clone)]
pub struct Sentence {
    pub id: i64,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct LeaderRow {
    pub id: i64,
    pub name: String,
    pub total: f64,
}

#[derive(Debug, Clone)]
pub struct NewScore {
    pub name: String,
    pub total: f64,
    pub reaction_ms: f64,
    pub reaction_pts: f64,
    pub wpm: f64,
    pub accuracy: f64,
    pub typing_pts: f64,
    pub memory_matched: i64,
    pub memory_len: i64,
    pub memory_pts: f64,
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open() -> Result<Self> {
        Self::open_at(&db_path())
    }

    pub fn open_at(path: &str) -> Result<Self> {
        let conn = Connection::open(path)?;
        // The game and the sentence manager may touch the file at the same time.
        conn.busy_timeout(Duration::from_secs(3))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS sentences (
                 id   INTEGER PRIMARY KEY AUTOINCREMENT,
                 text TEXT NOT NULL UNIQUE
             );
             CREATE TABLE IF NOT EXISTS scores (
                 id             INTEGER PRIMARY KEY AUTOINCREMENT,
                 name           TEXT NOT NULL,
                 total          REAL NOT NULL,
                 reaction_ms    REAL NOT NULL,
                 reaction_pts   REAL NOT NULL,
                 wpm            REAL NOT NULL,
                 accuracy       REAL NOT NULL,
                 typing_pts     REAL NOT NULL,
                 memory_matched INTEGER NOT NULL,
                 memory_len     INTEGER NOT NULL,
                 memory_pts     REAL NOT NULL,
                 created_at     TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
             );",
        )?;
        let db = Database { conn };
        db.seed_defaults()?;
        Ok(db)
    }

    /// Fill the sentence table with starter sentences exactly once
    /// (so deleting them all in the manager doesn't bring them back).
    fn seed_defaults(&self) -> Result<()> {
        let version: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?;
        if version < 1 {
            let tx = self.conn.unchecked_transaction()?;
            for s in DEFAULT_SENTENCES {
                tx.execute("INSERT OR IGNORE INTO sentences(text) VALUES (?1)", params![s])?;
            }
            tx.commit()?;
            self.conn.execute_batch("PRAGMA user_version = 1;")?;
        }
        Ok(())
    }

    // ---------------------------------------------------------------- sentences

    pub fn random_sentence(&self) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT text FROM sentences ORDER BY RANDOM() LIMIT 1",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()
    }

    pub fn list_sentences(&self) -> Result<Vec<Sentence>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, text FROM sentences ORDER BY id")?;
        let rows = stmt.query_map([], |r| {
            Ok(Sentence {
                id: r.get(0)?,
                text: r.get(1)?,
            })
        })?;
        let out: Result<Vec<Sentence>> = rows.collect();
        out
    }

    pub fn add_sentence(&self, text: &str) -> Result<i64> {
        self.conn
            .execute("INSERT INTO sentences(text) VALUES (?1)", params![text])?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_sentence(&self, id: i64, text: &str) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE sentences SET text = ?1 WHERE id = ?2",
            params![text, id],
        )?;
        Ok(n > 0)
    }

    pub fn delete_sentence(&self, id: i64) -> Result<bool> {
        let n = self
            .conn
            .execute("DELETE FROM sentences WHERE id = ?1", params![id])?;
        Ok(n > 0)
    }

    pub fn get_sentence(&self, id: i64) -> Result<Option<Sentence>> {
        self.conn
            .query_row(
                "SELECT id, text FROM sentences WHERE id = ?1",
                params![id],
                |r| {
                    Ok(Sentence {
                        id: r.get(0)?,
                        text: r.get(1)?,
                    })
                },
            )
            .optional()
    }

    // ------------------------------------------------------------- leaderboard

    pub fn insert_score(&self, s: &NewScore) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO scores
                (name, total, reaction_ms, reaction_pts, wpm, accuracy,
                 typing_pts, memory_matched, memory_len, memory_pts)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                s.name,
                s.total,
                s.reaction_ms,
                s.reaction_pts,
                s.wpm,
                s.accuracy,
                s.typing_pts,
                s.memory_matched,
                s.memory_len,
                s.memory_pts
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn top_scores(&self, limit: i64) -> Result<Vec<LeaderRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, total FROM scores ORDER BY total DESC, id ASC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], |r| {
            Ok(LeaderRow {
                id: r.get(0)?,
                name: r.get(1)?,
                total: r.get(2)?,
            })
        })?;
        let out: Result<Vec<LeaderRow>> = rows.collect();
        out
    }

    /// 1-based position of a run on the leaderboard (ties: earlier run ranks higher).
    pub fn rank_of(&self, id: i64) -> Result<i64> {
        self.conn.query_row(
            "SELECT 1 + COUNT(*) FROM scores s, scores me
             WHERE me.id = ?1
               AND (s.total > me.total OR (s.total = me.total AND s.id < me.id))",
            params![id],
            |r| r.get::<_, i64>(0),
        )
    }

    pub fn count_scores(&self) -> Result<i64> {
        self.conn
            .query_row("SELECT COUNT(*) FROM scores", [], |r| r.get::<_, i64>(0))
    }
}

const DEFAULT_SENTENCES: &[&str] = &[
    "The quick brown fox jumps over the lazy dog while the sun sets behind the hills.",
    "A good programmer looks both ways before crossing a one-way street.",
    "Rain tapped softly on the window as the kettle began to whistle in the kitchen.",
    "Every great journey begins with a single step and a slightly overpacked suitcase.",
    "She sells sea shells by the sea shore, and the shells she sells are surely sea shells.",
    "Typing quickly is easy, but typing quickly without mistakes takes real practice.",
    "The old lighthouse keeper counted the waves and trusted the stars to guide every ship.",
    "Our cat believes that every cardboard box is a castle that must be defended at all costs.",
    "Fresh bread, warm butter, and a quiet morning make for a perfect start to the day.",
    "When the code finally compiled without a single warning, the whole team cheered.",
    "Mountains do not move for anyone, but the river always finds a way around them.",
    "Please remember to save your work, drink some water, and stretch your legs once in a while.",
    "The market was crowded with colorful stalls selling spices, silk, and fresh mangoes.",
    "A steady pace will carry you farther than a sprint that ends in the first mile.",
    "Late at night the city hums quietly, as if it were dreaming of tomorrow.",
    "He packed a map, a compass, and a thermos of tea, then disappeared into the forest.",
    "Curiosity is the engine of learning, and questions are the fuel that keeps it running.",
    "The robot carefully watered the plants, then politely asked whether it could have a day off.",
    "Strong coffee and a clear plan can turn a chaotic Monday into a productive one.",
    "Clouds drifted lazily over the valley while children chased kites across the golden field.",
    "In the quiet library, even the turning of a page sounded like a small adventure.",
    "Patience is bitter, but its fruit is sweet, especially when you finally reach the summit.",
    "The festival lights flickered on one by one until the whole street glowed like a lantern.",
    "Practice does not make perfect, but it does make you faster, calmer, and a little bit wiser.",
];
