//! Reflex Arena: reaction test -> typing test -> memory test, with a SQLite leaderboard.

use ggez::conf::{WindowMode, WindowSetup};
use ggez::event::{self, EventHandler, MouseButton};
use ggez::glam::Vec2;
use ggez::graphics::{Canvas, Color, DrawParam, Quad, Rect, Text};
use ggez::input::keyboard::{KeyCode, KeyInput};
use ggez::{Context, ContextBuilder, GameError, GameResult};
use rand::Rng;
use reflex_arena::db::{Database, LeaderRow, NewScore};
use reflex_arena::scoring;
use std::cell::Cell;
use std::f32::consts::{PI, TAU};
use std::time::Instant;

// ------------------------------------------------------------------ layout
/// Design size. The real window can be any size: everything is scaled to fit.
const DESIGN_W: f32 = 1100.0;
const DESIGN_H: f32 = 700.0;
const BOARD_W: f32 = 300.0;
const BOARD_Y: f32 = 12.0;
const BOARD_H: f32 = 430.0;
const ROW_H: f32 = 30.0;
const THEME_BUTTON_X: f32 = 24.0;
const THEME_BUTTON_Y: f32 = 16.0;
const THEME_BUTTON_W: f32 = 160.0;
const THEME_BUTTON_H: f32 = 42.0;
/// ggez's default font is monospaced; one glyph is ~0.6 of the font size wide.
/// All text is placed on this grid so layout never depends on measuring text.
const GLYPH_W: f32 = 0.6;

// ---------------------------------------------------------------- game rules
const MAX_NAME: usize = 14;
const REACTION_ROUNDS: usize = 3;
const MEMORY_LEN: usize = 12;
const MEMORIZE_SECS: f32 = 10.0;
const TYPING_COLS: usize = 40;
const TYPING_SIZE: f32 = 28.0;
const TYPING_LINE_H: f32 = 46.0;

/// Password-generator style alphabet (visually ambiguous characters I, O, l, 0, 1 removed).
const PW_CHARS: &str = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*?-_+=";
const FALLBACK_SENTENCE: &str =
    "The quick brown fox jumps over the lazy dog while the sun sets behind the hills.";

// ------------------------------------------------------------------- helpers
fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb(r, g, b)
}
fn with_alpha(c: Color, a: f32) -> Color {
    Color::new(c.r, c.g, c.b, c.a * a.clamp(0.0, 1.0))
}
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    Color::new(lerp(a.r, b.r, t), lerp(a.g, b.g, t), lerp(a.b, b.b, t), lerp(a.a, b.a, t))
}
fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}
fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

fn gold() -> Color {
    rgb(255, 214, 10)
}
fn accent() -> Color {
    rgb(90, 200, 255)
}
fn dim() -> Color {
    rgb(150, 158, 185)
}

fn text_width(s: &str, size: f32) -> f32 {
    s.chars().count() as f32 * size * GLYPH_W
}

thread_local! {
    /// Window pixels per layout unit, set every frame in `draw`.
    static UI_SCALE: Cell<f32> = Cell::new(1.0);
    static UI_LIGHT_THEME: Cell<bool> = Cell::new(false);
}

fn themed_text_color(color: Color) -> Color {
    UI_LIGHT_THEME.with(|light| {
        let min = color.r.min(color.g).min(color.b);
        let max = color.r.max(color.g).max(color.b);
        if light.get() && max - min < 0.22 && (max > 0.7 || max < 0.55) {
            Color::new(0.12, 0.15, 0.22, color.a)
        } else if light.get() && relative_luminance(color) > 0.16 {
            let mut darker = color;
            for _ in 0..32 {
                darker.r *= 0.9;
                darker.g *= 0.9;
                darker.b *= 0.9;
                if relative_luminance(darker) <= 0.16 {
                    break;
                }
            }
            darker
        } else {
            color
        }
    })
}

fn relative_luminance(color: Color) -> f32 {
    fn linear(channel: f32) -> f32 {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    }

    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

fn themed_rect_color(color: Color) -> Color {
    UI_LIGHT_THEME.with(|light| {
        if light.get() && color.r < 0.2 && color.g < 0.22 && color.b < 0.35 {
            Color::new(0.90, 0.92, 0.96, color.a)
        } else {
            color
        }
    })
}

/// Text is rasterised at its real on-screen pixel size (size * scale) and then drawn
/// at 1/scale, so it stays sharp at any window size instead of being stretched.
fn text(cv: &mut Canvas, s: &str, x: f32, y: f32, size: f32, color: Color) {
    let k = UI_SCALE.with(|v| v.get()).max(0.05);
    if s.is_empty() || size * k < 1.0 {
        return;
    }
    let mut t = Text::new(s);
    t.set_scale(size * k);
    cv.draw(
        &t,
        DrawParam::default()
            .dest(Vec2::new(x, y))
            .scale(Vec2::splat(1.0 / k))
            .color(themed_text_color(color)),
    );
}
fn text_c(cv: &mut Canvas, s: &str, cx: f32, y: f32, size: f32, color: Color) {
    text(cv, s, cx - text_width(s, size) / 2.0, y, size, color);
}
fn text_r(cv: &mut Canvas, s: &str, right: f32, y: f32, size: f32, color: Color) {
    text(cv, s, right - text_width(s, size), y, size, color);
}
fn rect(cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, color: Color) {
    cv.draw(&Quad, DrawParam::new().dest_rect(Rect::new(x, y, w, h)).color(themed_rect_color(color)));
}
fn outline(cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, t: f32, color: Color) {
    rect(cv, x, y, w, t, color);
    rect(cv, x, y + h - t, w, t, color);
    rect(cv, x, y, t, h, color);
    rect(cv, x + w - t, y, t, h, color);
}

/// Split a sentence into display lines of at most `cols` characters, breaking on spaces.
/// Returns (start, end) character ranges that together cover the whole sentence.
fn wrap_ranges(chars: &[char], cols: usize) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let hard_end = (start + cols).min(chars.len());
        if hard_end == chars.len() {
            ranges.push((start, hard_end));
            break;
        }
        let found = (start..=hard_end).rev().find(|&i| chars[i] == ' ');
        let end = match found {
            Some(sp) if sp > start => sp + 1,
            _ => hard_end,
        };
        ranges.push((start, end));
        start = end;
    }
    ranges
}

fn random_secret(len: usize) -> String {
    let chars: Vec<char> = PW_CHARS.chars().collect();
    let mut rng = rand::thread_rng();
    (0..len).map(|_| chars[rng.gen_range(0..chars.len())]).collect()
}

fn rating(ms: f64) -> (&'static str, Color) {
    if ms < 200.0 {
        ("Lightning!", rgb(120, 230, 150))
    } else if ms < 250.0 {
        ("Fast!", rgb(150, 230, 120))
    } else if ms < 320.0 {
        ("Solid", rgb(255, 214, 10))
    } else if ms < 450.0 {
        ("A bit sleepy...", rgb(255, 160, 80))
    } else {
        ("Wake up!", rgb(255, 90, 100))
    }
}

// ---------------------------------------------------------------- game state
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scene {
    Name,
    ReactionReady,
    ReactionWaiting,
    ReactionGo,
    ReactionResult,
    TypingIntro,
    Typing,
    TypingDone,
    MemoryIntro,
    Memorize,
    Recall,
    Results,
}

struct Particle {
    pos: Vec2,
    vel: Vec2,
    life: f32,
    max_life: f32,
    size: f32,
    color: Color,
}

struct RunResult {
    name: String,
    reaction_times: Vec<f64>,
    avg_reaction_ms: f64,
    reaction_pts: f64,
    wpm: f64,
    accuracy: f64,
    typing_time: f64,
    typing_pts: f64,
    memory_matched: usize,
    memory_pts: f64,
    secret: String,
    recall: String,
    total: f64,
    rank: i64,
    entries: i64,
}

struct MainState {
    db: Database,
    scene: Scene,
    scene_time: f32,
    total_time: f32,
    name: String,
    light_theme: bool,

    // reaction test
    reaction_times: Vec<f64>,
    go_delay: f32,
    go_instant: Option<Instant>,
    early: bool,
    last_reaction_ms: f64,

    // typing test
    sentence: Vec<char>,
    lines: Vec<(usize, usize)>,
    typed: Vec<char>,
    typing_start: Option<Instant>,
    keystrokes: u32,
    correct_keystrokes: u32,
    typing_wpm: f64,
    typing_acc: f64,
    typing_time: f64,
    typing_pts: f64,

    // memory test
    secret: String,
    recall: Vec<char>,

    // results / leaderboard / effects
    result: Option<RunResult>,
    current_run_id: Option<i64>,
    leaderboard: Vec<LeaderRow>,
    particles: Vec<Particle>,
    shake: f32,
    /// Logical (scaled) size of the window, updated every frame.
    lw: f32,
    lh: f32,
}

impl MainState {
    fn new() -> GameResult<Self> {
        let db = Database::open()
            .map_err(|e| GameError::CustomError(format!("database error: {e}")))?;
        let mut s = MainState {
            db,
            scene: Scene::Name,
            scene_time: 0.0,
            total_time: 0.0,
            name: String::new(),
            light_theme: false,
            reaction_times: Vec::new(),
            go_delay: 3.0,
            go_instant: None,
            early: false,
            last_reaction_ms: 0.0,
            sentence: Vec::new(),
            lines: Vec::new(),
            typed: Vec::new(),
            typing_start: None,
            keystrokes: 0,
            correct_keystrokes: 0,
            typing_wpm: 0.0,
            typing_acc: 0.0,
            typing_time: 0.0,
            typing_pts: 0.0,
            secret: String::new(),
            recall: Vec::new(),
            result: None,
            current_run_id: None,
            leaderboard: Vec::new(),
            particles: Vec::new(),
            shake: 0.0,
            lw: DESIGN_W,
            lh: DESIGN_H,
        };
        s.refresh_leaderboard();
        Ok(s)
    }

    /// Left edge of the leaderboard panel (it hugs the right side of the window).
    fn board_x(&self) -> f32 {
        self.lw - BOARD_W - 12.0
    }

    /// Horizontal centre of the play area (everything left of the leaderboard).
    fn cx(&self) -> f32 {
        (self.board_x() - 12.0) / 2.0
    }

    fn set_scene(&mut self, scene: Scene) {
        self.scene = scene;
        self.scene_time = 0.0;
    }

    fn refresh_leaderboard(&mut self) {
        self.leaderboard = self.db.top_scores(10).unwrap_or_default();
    }

    fn burst(&mut self, origin: Vec2, count: usize, a0: f32, a1: f32) {
        let mut rng = rand::thread_rng();
        let palette = [
            rgb(255, 214, 10),
            rgb(255, 99, 132),
            rgb(54, 162, 235),
            rgb(75, 192, 120),
            rgb(190, 120, 255),
        ];
        for _ in 0..count {
            let ang = rng.gen_range(a0..a1);
            let speed = rng.gen_range(180.0..620.0);
            let life = rng.gen_range(0.9..1.8);
            self.particles.push(Particle {
                pos: origin,
                vel: Vec2::new(ang.cos() * speed, ang.sin() * speed),
                life,
                max_life: life,
                size: rng.gen_range(5.0..11.0),
                color: palette[rng.gen_range(0..palette.len())],
            });
        }
        if self.particles.len() > 600 {
            let extra = self.particles.len() - 600;
            self.particles.drain(0..extra);
        }
    }

    // ------------------------------------------------------------ game flow
    fn start_run(&mut self) {
        self.reaction_times.clear();
        self.early = false;
        self.typed.clear();
        self.typing_wpm = 0.0;
        self.typing_acc = 0.0;
        self.typing_time = 0.0;
        self.typing_pts = 0.0;
        self.result = None;
        self.current_run_id = None;
        self.set_scene(Scene::ReactionReady);
    }

    fn back_to_name(&mut self) {
        self.name.clear();
        self.result = None;
        self.current_run_id = None;
        self.set_scene(Scene::Name);
    }

    /// "Press any key / click" handler for every scene that works that way.
    fn press_any(&mut self) {
        let ready = self.scene_time > 0.3; // stops the previous key press from leaking through
        match self.scene {
            Scene::ReactionReady if ready => self.start_waiting(),
            Scene::ReactionWaiting => {
                self.shake = 1.0;
                self.early = true;
                self.set_scene(Scene::ReactionReady);
            }
            Scene::ReactionGo => {
                if let Some(t0) = self.go_instant.take() {
                    let ms = t0.elapsed().as_secs_f64() * 1000.0;
                    self.reaction_times.push(ms);
                    self.last_reaction_ms = ms;
                    if ms < 300.0 {
                        let n = if ms < 220.0 { 90 } else { 40 };
                        self.burst(Vec2::new(self.cx(), 260.0), n, 0.0, TAU);
                    }
                    self.set_scene(Scene::ReactionResult);
                }
            }
            Scene::ReactionResult if ready => {
                if self.reaction_times.len() >= REACTION_ROUNDS {
                    self.set_scene(Scene::TypingIntro);
                } else {
                    // One press is enough: go straight into the next round.
                    self.start_waiting();
                }
            }
            Scene::TypingIntro if ready => self.start_typing(),
            Scene::MemoryIntro if ready => {
                self.secret = random_secret(MEMORY_LEN);
                self.recall.clear();
                self.set_scene(Scene::Memorize);
            }
            _ => {}
        }
    }

    fn start_waiting(&mut self) {
        self.early = false;
        self.go_delay = rand::thread_rng().gen_range(2.0..4.0);
        self.set_scene(Scene::ReactionWaiting);
    }

    fn start_typing(&mut self) {
        let sentence = self
            .db
            .random_sentence()
            .ok()
            .flatten()
            .unwrap_or_else(|| FALLBACK_SENTENCE.to_string());
        self.sentence = sentence.chars().collect();
        self.lines = wrap_ranges(&self.sentence, TYPING_COLS);
        self.typed.clear();
        self.typing_start = None;
        self.keystrokes = 0;
        self.correct_keystrokes = 0;
        self.set_scene(Scene::Typing);
    }

    fn type_char(&mut self, ch: char) {
        // Ignore the character produced by the key press that started this scene.
        if self.scene_time < 0.2 || self.typed.len() >= self.sentence.len() {
            return;
        }
        if self.typing_start.is_none() {
            self.typing_start = Some(Instant::now());
        }
        let expected = self.sentence[self.typed.len()];
        self.keystrokes += 1;
        if ch == expected {
            self.correct_keystrokes += 1;
        }
        self.typed.push(ch);
        if self.typed.len() == self.sentence.len() {
            self.finish_typing();
        }
    }

    fn finish_typing(&mut self) {
        let elapsed = self
            .typing_start
            .map(|t| t.elapsed().as_secs_f64())
            .unwrap_or(1.0)
            .max(1.0);
        let correct = self
            .typed
            .iter()
            .zip(self.sentence.iter())
            .filter(|(a, b)| a == b)
            .count();
        let wpm = ((correct as f64 / 5.0) / (elapsed / 60.0)).min(300.0);
        self.typing_wpm = wpm;
        self.typing_time = elapsed;
        self.typing_acc = if self.keystrokes == 0 {
            0.0
        } else {
            self.correct_keystrokes as f64 / self.keystrokes as f64 * 100.0
        };
        self.typing_pts = scoring::typing_points(wpm);
        self.burst(Vec2::new(self.cx(), 260.0), 70, 0.0, TAU);
        self.set_scene(Scene::TypingDone);
    }

    fn submit_recall(&mut self) {
        let recall: String = self.recall.iter().collect();
        let (memory_pts, matched) = scoring::memory_points(&self.secret, &recall);
        let n = self.reaction_times.len().max(1) as f64;
        let avg_ms = self.reaction_times.iter().sum::<f64>() / n;
        let reaction_pts = scoring::reaction_points(avg_ms);
        let total = scoring::total_points(reaction_pts, self.typing_pts, memory_pts);
        let name = self.name.trim().to_string();

        let new_score = NewScore {
            name: name.clone(),
            total,
            reaction_ms: avg_ms,
            reaction_pts,
            wpm: self.typing_wpm,
            accuracy: self.typing_acc,
            typing_pts: self.typing_pts,
            memory_matched: matched as i64,
            memory_len: MEMORY_LEN as i64,
            memory_pts,
        };
        let (id, rank, entries) = match self.db.insert_score(&new_score) {
            Ok(id) => (
                Some(id),
                self.db.rank_of(id).unwrap_or(0),
                self.db.count_scores().unwrap_or(0),
            ),
            Err(e) => {
                eprintln!("could not save score: {e}");
                (None, 0, 0)
            }
        };
        self.current_run_id = id;
        self.refresh_leaderboard();

        self.result = Some(RunResult {
            name,
            reaction_times: self.reaction_times.clone(),
            avg_reaction_ms: avg_ms,
            reaction_pts,
            wpm: self.typing_wpm,
            accuracy: self.typing_acc,
            typing_time: self.typing_time,
            typing_pts: self.typing_pts,
            memory_matched: matched,
            memory_pts,
            secret: self.secret.clone(),
            recall,
            total,
            rank,
            entries,
        });

        // Celebrate: bigger for top-3 / above-average results.
        let n = if rank > 0 && rank <= 3 {
            110
        } else if total >= 50.0 {
            60
        } else {
            0
        };
        if n > 0 {
            self.burst(Vec2::new(60.0, 480.0), n, -PI * 0.45, -PI * 0.1);
            self.burst(Vec2::new(self.board_x() - 80.0, 480.0), n, -PI * 0.9, -PI * 0.55);
        }
        self.set_scene(Scene::Results);
    }

    // -------------------------------------------------------------- drawing
    /// (alpha, y_offset) for a slide-in/fade-in animation starting after `delay` seconds.
    fn appear(&self, delay: f32) -> (f32, f32) {
        let p = ease_out_cubic((self.scene_time - delay) / 0.45);
        (p, (1.0 - p) * 30.0)
    }

    fn prompt_alpha(&self) -> f32 {
        if self.scene_time < 0.3 {
            0.25
        } else {
            0.6 + 0.4 * ((self.total_time * 4.0).sin() * 0.5 + 0.5)
        }
    }

    fn background(&self) -> Color {
        match self.scene {
            Scene::ReactionWaiting => rgb(30, 170, 80),
            Scene::ReactionGo => rgb(225, 40, 50),
            _ if self.light_theme => rgb(246, 247, 251),
            _ => rgb(16, 18, 30),
        }
    }

    fn draw_ambient(&self, cv: &mut Canvas) {
        let t = self.total_time;
        for i in 0..22 {
            let f = i as f32;
            let size = 14.0 + (i % 5) as f32 * 10.0;
            let speed = 12.0 + (i % 4) as f32 * 8.0;
            let x = (f * 83.0 + t * speed) % (self.board_x() - 12.0);
            let y = (f * 131.0 + 40.0 - t * speed * 0.5).rem_euclid(self.lh);
            let a = 0.04 + 0.02 * ((t + f).sin() + 1.0);
            rect(cv, x, y, size, size, Color::new(0.4, 0.6, 1.0, a));
        }
    }

    fn draw_name(&self, cv: &mut Canvas) {
        let cx = self.cx();
        let t = self.total_time;
        let title = "REFLEX ARENA";
        let size = 64.0;
        let n = title.chars().count();
        let x0 = cx - text_width(title, size) / 2.0;
        for (i, ch) in title.chars().enumerate() {
            if ch == ' ' {
                continue;
            }
            let f = i as f32 / (n - 1) as f32;
            let y = 100.0 + (t * 2.5 + i as f32 * 0.55).sin() * 9.0;
            let col = lerp_color(accent(), rgb(255, 120, 200), f);
            text(cv, &ch.to_string(), x0 + i as f32 * size * GLYPH_W, y, size, col);
        }
        text_c(cv, "Reaction   -   Typing   -   Memory", cx, 190.0, 22.0, dim());
        text_c(cv, "Enter your name", cx, 285.0, 26.0, WHITE_SOFT);

        let (bx, by, bw, bh) = (cx - 230.0, 330.0, 460.0, 64.0);
        rect(cv, bx, by, bw, bh, Color::new(1.0, 1.0, 1.0, 0.06));
        let glow = lerp_color(accent(), rgb(255, 120, 200), (t * 1.5).sin() * 0.5 + 0.5);
        outline(cv, bx, by, bw, bh, 2.0, glow);
        let size = 34.0;
        let w = text_width(&self.name, size);
        text(cv, &self.name, cx - w / 2.0, by + 14.0, size, Color::WHITE);
        if (t * 2.5).sin() > -0.2 {
            rect(cv, cx + w / 2.0 + 3.0, by + 12.0, 3.0, 40.0, accent());
        }
        if self.name.trim().is_empty() {
            text_c(cv, "type your name...", cx, 420.0, 20.0, with_alpha(dim(), 0.6));
        } else {
            let a = 0.6 + 0.4 * ((t * 4.0).sin() * 0.5 + 0.5);
            text_c(cv, "Press ENTER to start", cx, 420.0, 22.0, with_alpha(gold(), a));
        }
        text_c(cv, "ESC quits", cx, self.lh - 40.0, 16.0, with_alpha(dim(), 0.6));
    }

    fn draw_reaction_ready(&self, cv: &mut Canvas) {
        let cx = self.cx();
        let sx = (self.shake * 45.0).sin() * self.shake * 16.0;
        let (a, dy) = self.appear(0.0);
        text_c(cv, "REACTION TEST", cx, 80.0 + dy, 52.0, with_alpha(accent(), a));
        let round = (self.reaction_times.len() + 1).min(REACTION_ROUNDS);
        text_c(cv, &format!("Round {round} of {REACTION_ROUNDS}"), cx + sx, 160.0, 30.0, WHITE_SOFT);

        for i in 0..REACTION_ROUNDS {
            let x = cx - 72.0 + i as f32 * 60.0 + sx;
            let done = i < self.reaction_times.len();
            let current = i == self.reaction_times.len();
            let pulse = if current { 0.6 + 0.4 * (self.total_time * 5.0).sin() } else { 1.0 };
            if done {
                rect(cv, x, 220.0, 36.0, 36.0, rgb(75, 200, 120));
            } else {
                outline(cv, x, 220.0, 36.0, 36.0, 3.0, with_alpha(accent(), pulse));
            }
        }

        if self.early {
            text_c(cv, "Too early! Wait for RED.", cx + sx, 300.0, 34.0, rgb(255, 90, 100));
        } else {
            text_c(cv, "The screen turns GREEN - wait for it...", cx, 300.0, 26.0, WHITE_SOFT);
            text_c(cv, "When it turns RED, press any key!", cx, 340.0, 26.0, WHITE_SOFT);
        }
        let label = if self.early { "Press any key to retry" } else { "Press any key to start" };
        text_c(cv, label, cx, 450.0, 26.0, with_alpha(gold(), self.prompt_alpha()));
    }

    fn draw_waiting(&self, cv: &mut Canvas) {
        let cx = self.cx();
        let round = (self.reaction_times.len() + 1).min(REACTION_ROUNDS);
        text_c(cv, &format!("Round {round} of {REACTION_ROUNDS}"), cx, 60.0, 28.0, with_alpha(Color::WHITE, 0.8));
        text_c(cv, "WAIT", cx, 250.0, 90.0, with_alpha(Color::WHITE, 0.9));
        for i in 0..3 {
            let phase = (self.total_time * 4.0 - i as f32 * 0.9).sin() * 0.5 + 0.5;
            rect(cv, cx - 52.0 + i as f32 * 40.0, 380.0, 20.0, 20.0, with_alpha(Color::WHITE, 0.3 + 0.7 * phase));
        }
        text_c(cv, "Don't press yet...", cx, 440.0, 26.0, with_alpha(Color::WHITE, 0.7));
    }

    fn draw_go(&self, cv: &mut Canvas) {
        let cx = self.cx();
        let size = 100.0 + (self.scene_time * 18.0).sin() * 6.0;
        text_c(cv, "PRESS NOW!", cx, 260.0, size, Color::WHITE);
    }

    fn draw_reaction_result(&self, cv: &mut Canvas) {
        let cx = self.cx();
        let p = ease_out_cubic(self.scene_time / 0.5);
        let pop = ease_out_back(self.scene_time / 0.35);
        let shown = self.last_reaction_ms * p as f64;
        text_c(cv, &format!("{shown:.0} ms"), cx, 140.0, 60.0 + 40.0 * pop, Color::WHITE);
        let (label, col) = rating(self.last_reaction_ms);
        let (a, dy) = self.appear(0.35);
        text_c(cv, label, cx, 290.0 + dy, 40.0, with_alpha(col, a));
        let times: Vec<String> = self.reaction_times.iter().map(|t| format!("{t:.0}")).collect();
        text_c(cv, &format!("Rounds so far: {} ms", times.join(" | ")), cx, 370.0, 22.0, dim());
        let label = if self.reaction_times.len() >= REACTION_ROUNDS {
            "Press any key for the typing test"
        } else {
            "Press any key to start the next round"
        };
        text_c(cv, label, cx, 450.0, 26.0, with_alpha(gold(), self.prompt_alpha()));
    }

    fn draw_intro(&self, cv: &mut Canvas, title: &str, lines: &[&str]) {
        let cx = self.cx();
        let (a, dy) = self.appear(0.0);
        text_c(cv, title, cx, 100.0 + dy, 56.0, with_alpha(accent(), a));
        for (i, l) in lines.iter().enumerate() {
            let (a, dy) = self.appear(0.15 + 0.12 * i as f32);
            text_c(cv, l, cx, 230.0 + i as f32 * 38.0 + dy, 24.0, with_alpha(WHITE_SOFT, a));
        }
        text_c(cv, "Press any key to begin", cx, 470.0, 26.0, with_alpha(gold(), self.prompt_alpha()));
    }

    fn draw_typing(&self, cv: &mut Canvas) {
        let cx = self.cx();
        text_c(cv, "TYPE THE SENTENCE", cx, 40.0, 24.0, dim());
        let live = match self.typing_start {
            Some(t0) => {
                let el = t0.elapsed().as_secs_f64();
                let correct = self.typed.iter().zip(self.sentence.iter()).filter(|(a, b)| a == b).count();
                if el > 1.0 {
                    format!("{:.0} wpm", (correct as f64 / 5.0) / (el / 60.0))
                } else {
                    "-- wpm".to_string()
                }
            }
            None => "start typing...".to_string(),
        };
        text_c(cv, &live, cx, 100.0, 40.0, accent());

        let cell = TYPING_SIZE * GLYPH_W;
        let x0 = cx - TYPING_COLS as f32 * cell / 2.0;
        let y0 = 200.0;
        let cursor = self.typed.len();
        for (li, &(s, e)) in self.lines.iter().enumerate() {
            let y = y0 + li as f32 * TYPING_LINE_H;
            for idx in s..e {
                let ch = self.sentence[idx];
                let x = x0 + (idx - s) as f32 * cell;
                let typed = idx < self.typed.len();
                let wrong = typed && self.typed[idx] != ch;
                if wrong && ch == ' ' {
                    rect(cv, x, y + TYPING_SIZE + 4.0, cell, 3.0, rgb(255, 90, 100));
                }
                if ch != ' ' {
                    let col = if !typed {
                        rgb(105, 112, 140)
                    } else if wrong {
                        rgb(255, 90, 100)
                    } else {
                        rgb(235, 240, 255)
                    };
                    text(cv, &ch.to_string(), x, y, TYPING_SIZE, col);
                }
                if idx == cursor {
                    let a = 0.6 + 0.4 * (self.total_time * 6.0).sin();
                    rect(cv, x - 1.0, y + 2.0, 3.0, TYPING_SIZE + 6.0, with_alpha(gold(), a));
                }
            }
        }

        let frac = if self.sentence.is_empty() { 0.0 } else { self.typed.len() as f32 / self.sentence.len() as f32 };
        rect(cv, cx - 300.0, 620.0, 600.0, 8.0, Color::new(1.0, 1.0, 1.0, 0.08));
        rect(cv, cx - 300.0, 620.0, 600.0 * frac, 8.0, accent());
        text_c(cv, "Backspace fixes mistakes", cx, 645.0, 16.0, with_alpha(dim(), 0.6));
    }

    fn draw_typing_done(&self, cv: &mut Canvas) {
        let cx = self.cx();
        let pop = ease_out_back(self.scene_time / 0.5);
        text_c(cv, "Typing complete!", cx, 110.0, 40.0, WHITE_SOFT);
        text_c(cv, &format!("{:.0} WPM", self.typing_wpm), cx, 190.0, 40.0 + 90.0 * pop, gold());
        let (a, dy) = self.appear(0.4);
        text_c(cv, &format!("Accuracy {:.0}%", self.typing_acc), cx, 360.0 + dy, 30.0, with_alpha(accent(), a));
    }

    fn draw_memorize(&self, cv: &mut Canvas) {
        let cx = self.cx();
        text_c(cv, "MEMORIZE THIS CODE", cx, 100.0, 40.0, accent());
        let size = 64.0;
        let cell = size * GLYPH_W;
        let x0 = cx - MEMORY_LEN as f32 * cell / 2.0;
        for (i, ch) in self.secret.chars().enumerate() {
            let p = ((self.scene_time - i as f32 * 0.07) / 0.35).clamp(0.0, 1.0);
            let pop = ease_out_back(p);
            let s = size * pop;
            let cx = x0 + i as f32 * cell + cell / 2.0;
            text_c(cv, &ch.to_string(), cx, 230.0 + (size - s) * 0.5, s, with_alpha(Color::WHITE, p));
        }
        let left = (MEMORIZE_SECS - self.scene_time).max(0.0);
        let frac = (left / MEMORIZE_SECS).clamp(0.0, 1.0);
        let (bw, bx, by) = (560.0, cx - 280.0, 380.0);
        rect(cv, bx, by, bw, 14.0, Color::new(1.0, 1.0, 1.0, 0.08));
        let mut col = lerp_color(rgb(235, 70, 80), rgb(75, 200, 120), frac);
        if left < 3.0 {
            col = with_alpha(col, 0.7 + 0.3 * (self.total_time * 12.0).sin());
        }
        rect(cv, bx, by, bw * frac, 14.0, col);
        let size = if left < 3.0 { 34.0 + (self.total_time * 12.0).sin().abs() * 6.0 } else { 34.0 };
        text_c(cv, &format!("{left:.1}s"), cx, 410.0, size, WHITE_SOFT);
    }

    fn draw_recall(&self, cv: &mut Canvas) {
        let cx = self.cx();
        let (a, dy) = self.appear(0.0);
        text_c(cv, "TYPE WHAT YOU SAW", cx, 100.0 + dy, 40.0, with_alpha(accent(), a));
        let (slot_w, step) = (44.0, 52.0);
        let x0 = cx - (MEMORY_LEN as f32 * step - 8.0) / 2.0;
        for i in 0..MEMORY_LEN {
            let x = x0 + i as f32 * step;
            let is_cur = i == self.recall.len();
            let col = if is_cur { with_alpha(gold(), 0.6 + 0.4 * (self.total_time * 6.0).sin()) } else { dim() };
            rect(cv, x, 310.0, slot_w, 4.0, col);
            if let Some(&ch) = self.recall.get(i) {
                text_c(cv, &ch.to_string(), x + slot_w / 2.0, 215.0, 64.0, Color::WHITE);
            }
        }
        text_c(cv, &format!("{}/{}", self.recall.len(), MEMORY_LEN), cx, 350.0, 22.0, dim());
        text_c(cv, "Case sensitive - press ENTER to submit", cx, 420.0, 24.0, with_alpha(gold(), self.prompt_alpha().max(0.6)));
    }

    fn draw_results(&self, cv: &mut Canvas) {
        let cx = self.cx();
        let Some(r) = &self.result else { return };
        let t = self.scene_time;
        let (a0, dy0) = self.appear(0.0);
        text_c(cv, &format!("RESULTS: {}", r.name), cx, 24.0 + dy0, 30.0, with_alpha(accent(), a0));
        text_c(cv, "TOTAL POINTS", cx, 72.0, 20.0, dim());
        let p = ease_out_cubic(t / 1.6);
        let col = if r.total >= 50.0 { rgb(120, 230, 150) } else { rgb(255, 200, 90) };
        text_c(cv, &format!("{:.1}", r.total * p as f64), cx, 96.0, 110.0, col);

        let ra = ((t - 1.0) / 0.4).clamp(0.0, 1.0);
        if r.rank > 0 {
            text_c(
                cv,
                &format!("Leaderboard position: #{} of {}", r.rank, r.entries),
                cx,
                218.0,
                28.0,
                with_alpha(gold(), ra),
            );
        }

        let times: Vec<String> = r.reaction_times.iter().map(|t| format!("{t:.0}")).collect();
        let cards: [(&str, f64, [String; 3]); 3] = [
            (
                "REACTION",
                r.reaction_pts,
                [
                    format!("Avg: {:.0} ms", r.avg_reaction_ms),
                    times.join(" / "),
                    format!("Rounds: {}", r.reaction_times.len()),
                ],
            ),
            (
                "TYPING",
                r.typing_pts,
                [
                    format!("{:.1} WPM", r.wpm),
                    format!("Accuracy: {:.0}%", r.accuracy),
                    format!("Time: {:.1}s", r.typing_time),
                ],
            ),
            (
                "MEMORY",
                r.memory_pts,
                [
                    format!("{} / {} correct", r.memory_matched, MEMORY_LEN),
                    format!("Code: {}", r.secret),
                    format!("You:  {}", r.recall),
                ],
            ),
        ];

        let (cw, ch, gap) = (220.0, 230.0, 14.0);
        let x0 = cx - (3.0 * cw + 2.0 * gap) / 2.0;
        for (i, (title, pts, lines)) in cards.iter().enumerate() {
            let cp = ease_out_cubic((t - 0.3 - i as f32 * 0.25) / 0.5);
            if cp <= 0.0 {
                continue;
            }
            let x = x0 + i as f32 * (cw + gap);
            let y = 285.0 + (1.0 - cp) * 60.0;
            rect(cv, x, y, cw, ch, Color::new(1.0, 1.0, 1.0, 0.06 * cp));
            outline(cv, x, y, cw, ch, 2.0, with_alpha(accent(), 0.6 * cp));
            text_c(cv, title, x + cw / 2.0, y + 12.0, 22.0, with_alpha(accent(), cp));
            let shown = pts * cp as f64;
            text_c(cv, &format!("{shown:.1}"), x + cw / 2.0, y + 44.0, 56.0, with_alpha(Color::WHITE, cp));
            rect(cv, x + 12.0, y + 118.0, cw - 24.0, 10.0, Color::new(1.0, 1.0, 1.0, 0.1 * cp));
            let bar_col = lerp_color(rgb(235, 70, 80), rgb(75, 200, 120), (*pts as f32 / 100.0).clamp(0.0, 1.0));
            rect(cv, x + 12.0, y + 118.0, (cw - 24.0) * (*pts as f32 / 100.0).clamp(0.0, 1.0) * cp, 10.0, with_alpha(bar_col, cp));
            for (li, line) in lines.iter().enumerate() {
                text(cv, line, x + 12.0, y + 146.0 + li as f32 * 26.0, 18.0, with_alpha(WHITE_SOFT, cp));
            }
        }

        if t > 1.5 {
            let a = 0.6 + 0.4 * ((self.total_time * 4.0).sin() * 0.5 + 0.5);
            text_c(cv, "Press ENTER to play again", cx, 590.0, 26.0, with_alpha(gold(), a));
        }
    }

    fn draw_row(&self, cv: &mut Canvas, xoff: f32, ry: f32, rank: i64, name: &str, total: f64, mine: bool) {
        let x = self.board_x() + xoff;
        if mine {
            let pulse = (self.total_time * 4.0).sin() * 0.5 + 0.5;
            rect(cv, x + 6.0, ry - 2.0, BOARD_W - 12.0, ROW_H - 2.0, with_alpha(gold(), 0.12 + 0.12 * pulse));
        }
        let rank_col = match rank {
            1 => gold(),
            2 => rgb(200, 205, 215),
            3 => rgb(205, 127, 50),
            _ => dim(),
        };
        text(cv, &format!("#{rank}"), x + 12.0, ry + 2.0, 18.0, rank_col);
        let shown: String = name.chars().take(MAX_NAME).collect();
        text(cv, &shown, x + 62.0, ry + 2.0, 18.0, if mine { Color::WHITE } else { WHITE_SOFT });
        text_r(cv, &format!("{total:.1}"), x + BOARD_W - 12.0, ry + 2.0, 18.0, if mine { gold() } else { WHITE_SOFT });
    }

    fn draw_leaderboard(&self, cv: &mut Canvas) {
        let (x, y, w) = (self.board_x(), BOARD_Y, BOARD_W);
        rect(cv, x, y, w, BOARD_H, Color::new(0.04, 0.05, 0.10, 0.86));
        let glow = 0.5 + 0.2 * (self.total_time * 2.0).sin();
        outline(cv, x, y, w, BOARD_H, 2.0, with_alpha(gold(), glow));
        text_c(cv, "LEADERBOARD", x + w / 2.0, y + 12.0, 24.0, gold());
        rect(cv, x + 12.0, y + 46.0, w - 24.0, 2.0, with_alpha(gold(), 0.4));

        if self.leaderboard.is_empty() {
            text_c(cv, "No scores yet", x + w / 2.0, y + 80.0, 18.0, dim());
        }
        // The newest entry slides in from the right on the results screen.
        let slide = if self.scene == Scene::Results {
            (1.0 - ease_out_cubic(self.scene_time / 0.8)) * w
        } else {
            0.0
        };
        let mut in_top = false;
        for (i, row) in self.leaderboard.iter().enumerate() {
            let mine = Some(row.id) == self.current_run_id;
            in_top |= mine;
            let ry = y + 56.0 + i as f32 * ROW_H;
            self.draw_row(cv, if mine { slide } else { 0.0 }, ry, i as i64 + 1, &row.name, row.total, mine);
        }
        if let (Some(_), Some(r)) = (self.current_run_id, &self.result) {
            if !in_top && r.rank > 0 {
                let n = self.leaderboard.len() as f32;
                text_c(cv, "...", x + w / 2.0, y + 56.0 + n * ROW_H, 18.0, dim());
                self.draw_row(cv, slide, y + 56.0 + (n + 1.0) * ROW_H, r.rank, &r.name, r.total, true);
            }
        }
    }

    fn draw_theme_toggle(&self, cv: &mut Canvas) {
        let label = if self.light_theme { "DARK MODE" } else { "LIGHT MODE" };
        rect(cv, THEME_BUTTON_X, THEME_BUTTON_Y, THEME_BUTTON_W, THEME_BUTTON_H, Color::new(0.04, 0.05, 0.10, 0.9));
        outline(cv, THEME_BUTTON_X, THEME_BUTTON_Y, THEME_BUTTON_W, THEME_BUTTON_H, 2.0, gold());
        text_c(cv, label, THEME_BUTTON_X + THEME_BUTTON_W / 2.0, THEME_BUTTON_Y + 12.0, 16.0, gold());
    }

    fn draw_particles(&self, cv: &mut Canvas) {
        for p in &self.particles {
            let a = (p.life / p.max_life).clamp(0.0, 1.0);
            rect(cv, p.pos.x, p.pos.y, p.size, p.size, with_alpha(p.color, a));
        }
    }

    fn draw_fade(&self, cv: &mut Canvas) {
        // No fade on the reaction screens: the colour change IS the stimulus.
        if matches!(self.scene, Scene::ReactionWaiting | Scene::ReactionGo) {
            return;
        }
        let a = (1.0 - self.scene_time / 0.35).clamp(0.0, 1.0);
        if a > 0.0 {
            rect(cv, 0.0, 0.0, self.lw, self.lh, Color::new(0.06, 0.07, 0.12, a * 0.9));
        }
    }
}

const WHITE_SOFT: Color = Color { r: 0.92, g: 0.94, b: 1.0, a: 1.0 };

// ------------------------------------------------------------- event handling
impl EventHandler for MainState {
    fn update(&mut self, ctx: &mut Context) -> GameResult {
        let dt = ctx.time.delta().as_secs_f32().min(0.1);
        self.total_time += dt;
        self.scene_time += dt;
        self.shake = (self.shake - dt * 2.0).max(0.0);

        for p in &mut self.particles {
            p.pos += p.vel * dt;
            p.vel.y += 900.0 * dt;
            p.vel *= 1.0 - 0.8 * dt;
            p.life -= dt;
        }
        self.particles.retain(|p| p.life > 0.0);

        match self.scene {
            Scene::ReactionWaiting if self.scene_time >= self.go_delay => {
                self.go_instant = Some(Instant::now());
                self.set_scene(Scene::ReactionGo);
            }
            Scene::Memorize if self.scene_time >= MEMORIZE_SECS => self.set_scene(Scene::Recall),
            Scene::TypingDone if self.scene_time >= 1.8 => self.set_scene(Scene::MemoryIntro),
            _ => {}
        }
        Ok(())
    }

    fn draw(&mut self, ctx: &mut Context) -> GameResult {
        // Scale the whole layout to the current window size (aspect ratio kept).
        let (w, h) = ctx.gfx.drawable_size();
        if w < 1.0 || h < 1.0 {
            return Ok(()); // minimised
        }
        let scale = (w / DESIGN_W).min(h / DESIGN_H);
        UI_SCALE.with(|v| v.set(scale));
        UI_LIGHT_THEME.with(|v| v.set(self.light_theme));
        self.lw = w / scale;
        self.lh = h / scale;
        let mut cv = Canvas::from_frame(ctx, self.background());
        cv.set_screen_coordinates(Rect::new(0.0, 0.0, self.lw, self.lh));
        if !matches!(self.scene, Scene::ReactionWaiting | Scene::ReactionGo) {
            self.draw_ambient(&mut cv);
        }
        match self.scene {
            Scene::Name => self.draw_name(&mut cv),
            Scene::ReactionReady => self.draw_reaction_ready(&mut cv),
            Scene::ReactionWaiting => self.draw_waiting(&mut cv),
            Scene::ReactionGo => self.draw_go(&mut cv),
            Scene::ReactionResult => self.draw_reaction_result(&mut cv),
            Scene::TypingIntro => self.draw_intro(
                &mut cv,
                "TYPING TEST",
                &[
                    "Type the sentence as fast and as accurately as you can.",
                    "The timer starts with your first keystroke.",
                ],
            ),
            Scene::Typing => self.draw_typing(&mut cv),
            Scene::TypingDone => self.draw_typing_done(&mut cv),
            Scene::MemoryIntro => self.draw_intro(
                &mut cv,
                "MEMORY TEST",
                &[
                    "You will see a random 12-character code for 10 seconds.",
                    "Then it vanishes - type it back exactly (case sensitive).",
                ],
            ),
            Scene::Memorize => self.draw_memorize(&mut cv),
            Scene::Recall => self.draw_recall(&mut cv),
            Scene::Results => self.draw_results(&mut cv),
        }
        self.draw_fade(&mut cv);
        self.draw_leaderboard(&mut cv);
        self.draw_particles(&mut cv);
        self.draw_theme_toggle(&mut cv);
        cv.finish(ctx)
    }

    fn key_down_event(&mut self, ctx: &mut Context, input: KeyInput, repeated: bool) -> GameResult {
        let key = input.keycode;
        if key == Some(KeyCode::Escape) {
            ctx.request_quit();
            return Ok(());
        }
        let enter = matches!(key, Some(KeyCode::Return) | Some(KeyCode::NumpadEnter));
        let back = key == Some(KeyCode::Back);
        match self.scene {
            Scene::Name => {
                if back {
                    self.name.pop();
                } else if enter && !repeated && !self.name.trim().is_empty() {
                    self.start_run();
                }
            }
            Scene::Typing => {
                if back && !self.typed.is_empty() {
                    self.typed.pop();
                }
            }
            Scene::Recall => {
                if back {
                    self.recall.pop();
                } else if enter && !repeated {
                    self.submit_recall();
                }
            }
            Scene::Results => {
                if enter && !repeated && self.scene_time > 0.6 {
                    self.back_to_name();
                }
            }
            _ => {
                if !repeated {
                    self.press_any();
                }
            }
        }
        Ok(())
    }

    fn mouse_button_down_event(&mut self, ctx: &mut Context, button: MouseButton, x: f32, y: f32) -> GameResult {
        if button == MouseButton::Left {
            let (w, h) = ctx.gfx.drawable_size();
            if w > 0.0 && h > 0.0 {
                let scale = (w / DESIGN_W).min(h / DESIGN_H);
                let (x, y) = (x / scale, y / scale);
                if (THEME_BUTTON_X..=THEME_BUTTON_X + THEME_BUTTON_W).contains(&x)
                    && (THEME_BUTTON_Y..=THEME_BUTTON_Y + THEME_BUTTON_H).contains(&y)
                {
                    self.light_theme = !self.light_theme;
                    return Ok(());
                }
            }
        }
        self.press_any();
        Ok(())
    }

    fn text_input_event(&mut self, _ctx: &mut Context, ch: char) -> GameResult {
        if ch.is_control() {
            return Ok(());
        }
        match self.scene {
            Scene::Name => {
                if self.name.chars().count() < MAX_NAME {
                    self.name.push(ch);
                }
            }
            Scene::Typing => self.type_char(ch),
            Scene::Recall => {
                if self.recall.len() < MEMORY_LEN {
                    self.recall.push(ch);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn main() -> GameResult {
    let (ctx, event_loop) = ContextBuilder::new("reflex_arena", "reflex")
        .window_setup(WindowSetup::default().title("Reflex Arena").vsync(true))
        .window_mode(WindowMode::default().dimensions(DESIGN_W, DESIGN_H).resizable(true).min_dimensions(640.0, 400.0))
        .build()?;
    let state = MainState::new()?;
    event::run(ctx, event_loop, state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_theme_darkens_bright_text_colors() {
        UI_LIGHT_THEME.with(|light| light.set(true));

        for color in [gold(), accent(), rating(150.0).1] {
            assert!(relative_luminance(themed_text_color(color)) <= 0.16);
        }

        UI_LIGHT_THEME.with(|light| light.set(false));
    }
}
