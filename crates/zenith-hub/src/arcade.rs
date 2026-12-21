//! Native Rust Arcade cabinet backend (`arcade`): high scores, favourites,
//! recent runs, deterministic daily challenge seed, and one-move undo.

use crate::json::{self, Value};
use crate::util::{
    json_err, json_ok, next_id, now_ms, parse_query, read_json_file, valid_iso_date, write_atomic,
};
use crate::AppContext;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const MAX_STATE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_RUNS: usize = 120;
const MAX_UNDO: usize = 20;

struct CabinetGame {
    id: &'static str,
    title: &'static str,
    category: &'static str,
    tagline: &'static str,
    controls: &'static str,
}

const CATALOG: &[CabinetGame] = &[
    CabinetGame {
        id: "snake",
        title: "Vector Snake",
        category: "action",
        tagline: "Steer a crisp grid ribbon, collect sparks and survive the speed ramp",
        controls: "Arrow keys or WASD · Space pauses · R restarts",
    },
    CabinetGame {
        id: "breaker",
        title: "Orbit Breaker",
        category: "action",
        tagline: "Deflect the pulse orb across layered prism bricks for chain multipliers",
        controls: "Left / Right or mouse · Space launches & pauses · R restarts",
    },
    CabinetGame {
        id: "tiles2048",
        title: "2048 Tiles",
        category: "puzzle",
        tagline: "Slide and merge matching powers of two on a calm 4×4 board",
        controls: "Arrow keys or WASD · R starts a fresh board",
    },
    CabinetGame {
        id: "memory",
        title: "Pulse Sequence",
        category: "puzzle",
        tagline: "Watch the four-pad pattern light up and replay longer chains each round",
        controls: "1–4 keys or click pads · R restarts",
    },
];

#[derive(Clone, Debug, Default)]
struct GameStats {
    high_score: u64,
    best_level: u64,
    plays: u64,
    total_score: u64,
}

impl GameStats {
    fn to_json(&self) -> Value {
        json::obj([
            ("highScore", Value::from(self.high_score)),
            ("bestLevel", Value::from(self.best_level)),
            ("plays", Value::from(self.plays)),
            ("totalScore", Value::from(self.total_score)),
        ])
    }

    fn from_json(v: &Value) -> Self {
        Self {
            high_score: v.u64_of("highScore").unwrap_or(0),
            best_level: v.u64_of("bestLevel").unwrap_or(0),
            plays: v.u64_of("plays").unwrap_or(0),
            total_score: v.u64_of("totalScore").unwrap_or(0),
        }
    }
}

#[derive(Clone, Debug)]
struct RunRecord {
    id: String,
    game_id: String,
    score: u64,
    level: u64,
    duration_sec: u64,
    is_record: bool,
    created_at: u64,
}

impl RunRecord {
    fn to_json(&self) -> Value {
        json::obj([
            ("id", Value::from(self.id.as_str())),
            ("gameId", Value::from(self.game_id.as_str())),
            ("score", Value::from(self.score)),
            ("level", Value::from(self.level)),
            ("durationSec", Value::from(self.duration_sec)),
            ("isRecord", Value::Bool(self.is_record)),
            ("createdAt", Value::from(self.created_at)),
        ])
    }

    fn from_json(v: &Value) -> Option<Self> {
        let game_id = v.str_of("gameId")?;
        if !CATALOG.iter().any(|g| g.id == game_id) {
            return None;
        }
        Some(Self {
            id: v.str_of("id")?.to_string(),
            game_id: game_id.to_string(),
            score: v.u64_of("score").unwrap_or(0),
            level: v.u64_of("level").unwrap_or(1),
            duration_sec: v.u64_of("durationSec").unwrap_or(0),
            is_record: v.bool_of("isRecord").unwrap_or(false),
            created_at: v.u64_of("createdAt").unwrap_or(0),
        })
    }
}

#[derive(Clone, Debug)]
struct ArcadeSnapshot {
    what: String,
    stats: Option<HashMap<String, GameStats>>,
    favourites: HashSet<String>,
    runs: Option<Vec<RunRecord>>,
}

#[derive(Default)]
struct ArcadeState {
    stats: HashMap<String, GameStats>,
    favourites: HashSet<String>,
    runs: Vec<RunRecord>,
    undo: Vec<ArcadeSnapshot>,
}

fn state_path(home: &Path) -> PathBuf {
    home.join("apps").join("arcade").join("state.json")
}

fn load_state(home: &Path) -> Result<ArcadeState, String> {
    let Some(v) = read_json_file(&state_path(home), MAX_STATE_BYTES)? else {
        return Ok(ArcadeState::default());
    };
    let mut stats = HashMap::new();
    if let Some(Value::Obj(pairs)) = v.get("stats") {
        for (k, sv) in pairs {
            if CATALOG.iter().any(|g| g.id == k) {
                stats.insert(k.clone(), GameStats::from_json(sv));
            }
        }
    }
    let favourites = v
        .get("favourites")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .filter(|id| CATALOG.iter().any(|g| g.id == *id))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let runs = v
        .get("runs")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(RunRecord::from_json).collect())
        .unwrap_or_default();
    let undo = v
        .get("undo")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|u| {
                    let us = u.get("stats").and_then(|sv| {
                        let Value::Obj(pairs) = sv else {
                            return None;
                        };
                        let mut m = HashMap::new();
                        for (k, val) in pairs {
                            m.insert(k.clone(), GameStats::from_json(val));
                        }
                        Some(m)
                    });
                    let ufav = u
                        .get("favourites")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    let uruns = u
                        .get("runs")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(RunRecord::from_json).collect());
                    Some(ArcadeSnapshot {
                        what: u.str_of("what")?.to_string(),
                        stats: us,
                        favourites: ufav,
                        runs: uruns,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(ArcadeState {
        stats,
        favourites,
        runs,
        undo,
    })
}

fn stats_to_json(map: &HashMap<String, GameStats>) -> Value {
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    Value::Obj(
        keys.into_iter()
            .map(|k| (k.clone(), map[k].to_json()))
            .collect(),
    )
}

fn favs_to_json(set: &HashSet<String>) -> Value {
    let mut list: Vec<&String> = set.iter().collect();
    list.sort();
    Value::Arr(list.into_iter().map(|s| Value::from(s.as_str())).collect())
}

fn save_state(home: &Path, st: &ArcadeState) -> Result<(), String> {
    let val = json::obj([
        ("stats", stats_to_json(&st.stats)),
        ("favourites", favs_to_json(&st.favourites)),
        (
            "runs",
            Value::Arr(st.runs.iter().map(RunRecord::to_json).collect()),
        ),
        (
            "undo",
            Value::Arr(
                st.undo
                    .iter()
                    .map(|u| {
                        json::obj([
                            ("what", Value::from(u.what.as_str())),
                            (
                                "stats",
                                u.stats.as_ref().map(stats_to_json).unwrap_or(Value::Null),
                            ),
                            ("favourites", favs_to_json(&u.favourites)),
                            (
                                "runs",
                                u.runs
                                    .as_ref()
                                    .map(|r| Value::Arr(r.iter().map(RunRecord::to_json).collect()))
                                    .unwrap_or(Value::Null),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]);
    write_atomic(&state_path(home), val.to_json().as_bytes())
}

fn push_undo(st: &mut ArcadeState, what: impl Into<String>, include_scores: bool) {
    st.undo.push(ArcadeSnapshot {
        what: what.into(),
        stats: include_scores.then(|| st.stats.clone()),
        favourites: st.favourites.clone(),
        runs: include_scores.then(|| st.runs.clone()),
    });
    if st.undo.len() > MAX_UNDO {
        st.undo.remove(0);
    }
}

/// Deterministic FNV-1a 32-bit daily challenge seed from `YYYY-MM-DD`.
fn daily_challenge(today_iso: &str) -> (&'static CabinetGame, u32) {
    let mut hash: u32 = 2_166_136_261;
    for b in today_iso.bytes() {
        hash ^= b as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    let game = &CATALOG[(hash as usize) % CATALOG.len()];
    (game, hash)
}

fn build_overview(st: &ArcadeState, today_iso: &str, what: Option<&str>) -> Value {
    let (daily_game, seed) = daily_challenge(today_iso);
    let mut total_plays = 0u64;
    let mut best_combined = 0u64;

    let games_json: Vec<Value> = CATALOG
        .iter()
        .map(|g| {
            let gs = st.stats.get(g.id).cloned().unwrap_or_default();
            total_plays += gs.plays;
            best_combined += gs.high_score;
            json::obj([
                ("id", Value::from(g.id)),
                ("title", Value::from(g.title)),
                ("category", Value::from(g.category)),
                ("tagline", Value::from(g.tagline)),
                ("controls", Value::from(g.controls)),
                ("favourite", Value::Bool(st.favourites.contains(g.id))),
                ("highScore", Value::from(gs.high_score)),
                ("bestLevel", Value::from(gs.best_level)),
                ("plays", Value::from(gs.plays)),
                ("totalScore", Value::from(gs.total_score)),
                ("isDaily", Value::Bool(g.id == daily_game.id)),
            ])
        })
        .collect();

    let daily = json::obj([
        ("date", Value::from(today_iso)),
        ("gameId", Value::from(daily_game.id)),
        ("gameTitle", Value::from(daily_game.title)),
        ("seed", Value::from(seed as u64)),
    ]);

    let mut out = json::obj([
        ("games", Value::Arr(games_json)),
        ("daily", daily),
        (
            "runs",
            Value::Arr(st.runs.iter().take(40).map(RunRecord::to_json).collect()),
        ),
        (
            "counts",
            json::obj([
                ("games", Value::from(CATALOG.len() as u64)),
                ("totalPlays", Value::from(total_plays)),
                ("combinedBest", Value::from(best_combined)),
                ("favourites", Value::from(st.favourites.len() as u64)),
            ]),
        ),
        ("canUndo", Value::Bool(!st.undo.is_empty())),
        (
            "undoWhat",
            match st.undo.last() {
                Some(u) => Value::from(u.what.as_str()),
                None => Value::Null,
            },
        ),
    ]);
    if let Some(w) = what {
        out.set("what", Value::from(w));
    }
    out
}

/// HTTP entry point for `/api/app/arcade` and `/api/app/arcade/<subpath>`.
pub fn handle(
    ctx: &AppContext<'_>,
    method: &str,
    subpath: &str,
    query: &str,
    body: &str,
) -> (u16, String) {
    let mut st = match load_state(ctx.home) {
        Ok(s) => s,
        Err(e) => return json_err(500, format!("Arcade cabinet state could not open: {e}")),
    };
    let qmap = parse_query(query);
    let today_iso = qmap
        .get("today")
        .filter(|d| valid_iso_date(d))
        .cloned()
        .unwrap_or_else(|| crate::reps::epoch_days_to_iso((now_ms() / 86_400_000) as i64));

    match (method, subpath) {
        ("GET", "") => json_ok(&build_overview(&st, &today_iso, None)),
        ("POST", "score") => {
            let Ok(v) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let game_id = v.str_of("gameId").unwrap_or("").trim();
            let Some(game) = CATALOG.iter().find(|g| g.id == game_id) else {
                return json_err(404, "unknown cabinet game");
            };
            let Some(raw_score) = v
                .get("score")
                .and_then(Value::as_f64)
                .filter(|n| {
                    n.is_finite()
                        && *n >= 0.0
                        && !n.is_sign_negative()
                        && n.fract() == 0.0
                        && *n <= u64::MAX as f64
                })
                .map(|n| n as u64)
            else {
                return json_err(400, "score must be a non-negative integer");
            };
            let score = raw_score.min(100_000_000);
            let level = v.u64_of("level").unwrap_or(1).clamp(1, 9999);
            let duration_sec = v.u64_of("durationSec").unwrap_or(0).min(86_400);

            let entry = st.stats.entry(game.id.to_string()).or_default();
            let is_record = score > entry.high_score;
            if is_record {
                entry.high_score = score;
            }
            if level > entry.best_level {
                entry.best_level = level;
            }
            entry.plays = entry.plays.saturating_add(1);
            entry.total_score = entry.total_score.saturating_add(score);

            st.runs.insert(
                0,
                RunRecord {
                    id: next_id("run"),
                    game_id: game.id.to_string(),
                    score,
                    level,
                    duration_sec,
                    is_record,
                    created_at: now_ms(),
                },
            );
            st.runs.truncate(MAX_RUNS);
            if let Err(e) = save_state(ctx.home, &st) {
                return json_err(500, e);
            }
            let msg = if is_record && score > 0 {
                format!("New record in {}: {} pts", game.title, score)
            } else {
                format!("Saved {} run: {} pts", game.title, score)
            };
            json_ok(&build_overview(&st, &today_iso, Some(&msg)))
        }
        ("POST", "favourite") => {
            let Ok(v) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let game_id = v.str_of("gameId").unwrap_or("").trim();
            let Some(game) = CATALOG.iter().find(|g| g.id == game_id) else {
                return json_err(404, "unknown cabinet game");
            };
            push_undo(&mut st, format!("star {}", game.title), false);
            let added = if st.favourites.contains(game.id) {
                st.favourites.remove(game.id);
                false
            } else {
                st.favourites.insert(game.id.to_string());
                true
            };
            if let Err(e) = save_state(ctx.home, &st) {
                return json_err(500, e);
            }
            let msg = if added {
                format!("Starred {}", game.title)
            } else {
                format!("Unstarred {}", game.title)
            };
            json_ok(&build_overview(&st, &today_iso, Some(&msg)))
        }
        ("POST", "reset") => {
            let Ok(v) = json::parse(body) else {
                return json_err(400, "invalid JSON body");
            };
            let target_id = v.str_of("gameId").map(str::trim).filter(|s| !s.is_empty());
            if let Some(gid) = target_id {
                let Some(game) = CATALOG.iter().find(|g| g.id == gid) else {
                    return json_err(404, "unknown cabinet game");
                };
                push_undo(&mut st, format!("reset {} scores", game.title), true);
                st.stats.remove(gid);
                st.runs.retain(|r| r.game_id != gid);
                if let Err(e) = save_state(ctx.home, &st) {
                    return json_err(500, e);
                }
                let msg = format!("Reset scores for {}", game.title);
                json_ok(&build_overview(&st, &today_iso, Some(&msg)))
            } else {
                push_undo(&mut st, "reset all Arcade scores", true);
                st.stats.clear();
                st.runs.clear();
                if let Err(e) = save_state(ctx.home, &st) {
                    return json_err(500, e);
                }
                json_ok(&build_overview(
                    &st,
                    &today_iso,
                    Some("Reset all Arcade scores"),
                ))
            }
        }
        ("POST", "undo") => {
            let Some(snap) = st.undo.pop() else {
                return json_err(400, "nothing to undo");
            };
            if let Some(prev_stats) = snap.stats {
                st.stats = prev_stats;
            }
            st.favourites = snap.favourites;
            if let Some(prev_runs) = snap.runs {
                st.runs = prev_runs;
            }
            if let Err(e) = save_state(ctx.home, &st) {
                return json_err(500, e);
            }
            let msg = format!("Undone: {}", snap.what);
            json_ok(&build_overview(&st, &today_iso, Some(&msg)))
        }
        _ => json_err(404, "unknown Arcade route"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn records_high_scores_favourites_and_undoes_reset() {
        let dir = std::env::temp_dir().join(format!(
            "zenith-arcade-test-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let ctx = AppContext {
            home: &dir,
            user_home: &dir,
            forge_root: &dir,
            repo_root: &dir,
            remote: false,
            activity: &[],
            notices: &[],
        };

        // Negative, fractional, overflow or non-numeric scores are rejected.
        for bad in [
            r#"{"gameId":"snake","score":-10,"level":1,"durationSec":5}"#,
            r#"{"gameId":"snake","score":12.5,"level":1,"durationSec":5}"#,
            r#"{"gameId":"snake","score":1e20,"level":1,"durationSec":5}"#,
            r#"{"gameId":"snake","score":"10","level":1,"durationSec":5}"#,
            r#"{"gameId":"snake","score":null,"level":1,"durationSec":5}"#,
            r#"{"gameId":"snake","level":1,"durationSec":5}"#,
        ] {
            let (c_bad, _) = handle(&ctx, "POST", "score", "today=2026-12-06", bad);
            assert_eq!(c_bad, 400, "expected 400 for {bad}");
        }

        let (c1, b1) = handle(
            &ctx,
            "POST",
            "score",
            "today=2026-12-06",
            r#"{"gameId":"snake","score":420,"level":5,"durationSec":48}"#,
        );
        assert_eq!(c1, 200);
        assert!(b1.contains("New record in Vector Snake"));

        // Lower score increases plays without lowering highScore.
        let (c2, _) = handle(
            &ctx,
            "POST",
            "score",
            "today=2026-12-06",
            r#"{"gameId":"snake","score":180,"level":2,"durationSec":20}"#,
        );
        assert_eq!(c2, 200);

        // Reset snake scores, then undo!
        let (rc, _) = handle(
            &ctx,
            "POST",
            "reset",
            "today=2026-12-06",
            r#"{"gameId":"snake"}"#,
        );
        assert_eq!(rc, 200);
        let (uc, ub) = handle(&ctx, "POST", "undo", "today=2026-12-06", "{}");
        assert_eq!(uc, 200);
        let v = json::parse(&ub).unwrap();
        let snake = &v.get("games").unwrap().as_array().unwrap()[0];
        assert_eq!(snake.u64_of("highScore"), Some(420));
        assert_eq!(snake.u64_of("plays"), Some(2));

        // Star snake, then score 900, then undo Star: 900 score MUST remain intact (#3).
        let (fc, _) = handle(
            &ctx,
            "POST",
            "favourite",
            "today=2026-12-06",
            r#"{"gameId":"snake"}"#,
        );
        assert_eq!(fc, 200);
        let (sc, _) = handle(
            &ctx,
            "POST",
            "score",
            "today=2026-12-06",
            r#"{"gameId":"snake","score":900,"level":8,"durationSec":60}"#,
        );
        assert_eq!(sc, 200);
        let (ufc, ufb) = handle(&ctx, "POST", "undo", "today=2026-12-06", "{}");
        assert_eq!(ufc, 200);
        let v_fav = json::parse(&ufb).unwrap();
        let snake_fav = &v_fav.get("games").unwrap().as_array().unwrap()[0];
        assert_eq!(snake_fav.u64_of("highScore"), Some(900));
        assert_eq!(snake_fav.bool_of("favourite"), Some(false));

        let _ = fs::remove_dir_all(&dir);
    }
}
