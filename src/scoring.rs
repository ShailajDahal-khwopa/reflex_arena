//! Point calculation for the three minigames.
//!
//! Every minigame is scored 0..100 and the final score is the plain average of
//! the three, so each game contributes exactly one third of the total.
//!
//! Each game uses a smooth "S-curve":   points = 100 / (1 + (x / MEDIAN)^STEEPNESS)
//! (inverted for "bigger is better" metrics). The curve is anchored so that a
//! typical human result scores exactly 50, and it can never leave 0..100.
//!
//! The anchors below come from commonly published averages, NOT from data
//! collected with this game. Once you have a good number of rows in the
//! `scores` table, nudge the MEDIAN values until the average total is ~50.

/// Median visual reaction time (ms). Published averages sit around 250-290 ms.
pub const REACTION_MEDIAN_MS: f64 = 280.0;
pub const REACTION_STEEPNESS: f64 = 4.0;

/// Typical typing speed (WPM). Most people sit around 38-45 WPM.
pub const TYPING_MEDIAN_WPM: f64 = 40.0;
pub const TYPING_STEEPNESS: f64 = 2.0;

/// Reaction: lower is better.
///   150 ms -> ~92 pts, 200 ms -> ~79, 280 ms -> 50, 400 ms -> ~19, 600 ms -> ~4
pub fn reaction_points(avg_ms: f64) -> f64 {
    100.0 / (1.0 + (avg_ms.max(0.0) / REACTION_MEDIAN_MS).powf(REACTION_STEEPNESS))
}

/// Typing: higher is better. `wpm` is net WPM (only correct characters count).
///   20 WPM -> 20 pts, 40 WPM -> 50, 80 WPM -> 80, 120 WPM -> ~90
pub fn typing_points(wpm: f64) -> f64 {
    if wpm <= 0.0 {
        return 0.0;
    }
    100.0 / (1.0 + (TYPING_MEDIAN_WPM / wpm).powf(TYPING_STEEPNESS))
}

/// Memory: similarity between the secret and what was typed, based on edit
/// distance (so one missed character doesn't ruin everything after it).
/// Returns (points, number_of_characters_matched).
///   12/12 -> 100 pts, 6/12 -> 50 pts, 0/12 -> 0 pts
pub fn memory_points(target: &str, typed: &str) -> (f64, usize) {
    let t: Vec<char> = target.chars().collect();
    let u: Vec<char> = typed.chars().collect();
    let max_len = t.len().max(u.len());
    if max_len == 0 {
        return (0.0, 0);
    }
    let dist = levenshtein(&t, &u);
    let matched = max_len.saturating_sub(dist);
    (100.0 * matched as f64 / max_len as f64, matched)
}

/// Each game is worth one third of the total (0..100).
pub fn total_points(reaction: f64, typing: f64, memory: f64) -> f64 {
    (reaction + typing + memory) / 3.0
}

pub fn levenshtein(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medians_score_fifty() {
        assert!((reaction_points(REACTION_MEDIAN_MS) - 50.0).abs() < 1e-9);
        assert!((typing_points(TYPING_MEDIAN_WPM) - 50.0).abs() < 1e-9);
    }

    #[test]
    fn memory_scoring() {
        assert_eq!(memory_points("abc", "abc"), (100.0, 3));
        assert_eq!(memory_points("abc", ""), (0.0, 0));
    }

    #[test]
    fn edit_distance() {
        let a: Vec<char> = "kitten".chars().collect();
        let b: Vec<char> = "sitting".chars().collect();
        assert_eq!(levenshtein(&a, &b), 3);
    }
}
