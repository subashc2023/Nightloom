//! Tuning values read at use time, not built in (nightshift item 1246).
//!
//! His words: "make it like a setting or something built into the app so
//! that like you can change it easily without having to retrigger a whole
//! ass build". The numbers that moved most often (the auto-compact floors,
//! the OpenRouter helper's cap, turns and model) live in
//! `<config dir>/tuning.json`, written by Settings → Tuning, and every user
//! reads [`current`] at the moment it needs the value — the clock's next
//! tick, the next helper spawn, the next kit sent to the away server.
//!
//! **Only his changes are on disk.** The file holds the fields that differ
//! from the built-in defaults, so a later build that changes a default he
//! never touched still takes effect; Reset removes the field.
//!
//! **Never a bad value.** [`validate`] refuses a value in words and nothing
//! is written. A file that does not read (missing, not JSON, a field of the
//! wrong type or out of range) gives the built-in value for that field
//! alone; an unknown field (a newer build's) is ignored and kept.

use crate::agent::cross;
use crate::auto_compact;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::Path;

/// `<config dir>/tuning.json`.
pub const FILE: &str = "tuning.json";

/// The largest floor he can set: a 1M-token window is the biggest there is.
pub const FLOOR_MAX: u64 = 1_000_000;
/// The smallest OpenRouter helper cap, in dollars of Claude Code's estimate.
pub const CAP_MIN_USD: f64 = 0.10;
/// The largest cap: real money, so a slip like 250 for 2.50 is refused.
pub const CAP_MAX_USD: f64 = 25.0;
/// The batch tool's cap per output file (item 1278, blocker 2709): its
/// default, and the range he can set.
pub const BATCH_CAP_USD: f64 = 5.0;
pub const BATCH_CAP_MIN_USD: f64 = 0.10;
pub const BATCH_CAP_MAX_USD: f64 = 100.0;
/// The turn limit's range for one OpenRouter helper.
pub const TURNS_MIN: u32 = 1;
pub const TURNS_MAX: u32 = 200;

/// Every tuning value, today's numbers as the defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tuning {
    /// The auto-compact floor for Opus and any model without a rule of its
    /// own, in tokens of context ([`auto_compact::FLOOR`]).
    pub opus_floor: u64,
    /// The Fable floor ([`auto_compact::FLOOR_FABLE`]).
    pub fable_floor: u64,
    /// Sonnet chats are never compacted automatically.
    pub sonnet_never: bool,
    /// The OpenRouter helper's dollar cap, on Claude Code's own estimate
    /// ([`cross::OPENROUTER_MAX_USD`]).
    pub openrouter_cap_usd: f64,
    /// The OpenRouter helper's turn limit ([`cross::OPENROUTER_MAX_TURNS`]).
    pub openrouter_max_turns: u32,
    /// The OpenRouter helper's model ([`cross::OPENROUTER_MODEL`]).
    pub openrouter_model: String,
    /// The most one batch output file may spend (item 1278, blocker 2709):
    /// a batch's own ceiling above it is refused. Absent in a file sent by
    /// an older page: the default.
    #[serde(default = "batch_cap_default")]
    pub batch_cap_usd: f64,
}

fn batch_cap_default() -> f64 {
    BATCH_CAP_USD
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            opus_floor: auto_compact::FLOOR,
            fable_floor: auto_compact::FLOOR_FABLE,
            sonnet_never: true,
            openrouter_cap_usd: cross::OPENROUTER_MAX_USD,
            openrouter_max_turns: cross::OPENROUTER_MAX_TURNS,
            openrouter_model: cross::OPENROUTER_MODEL.to_string(),
            batch_cap_usd: BATCH_CAP_USD,
        }
    }
}

impl Tuning {
    /// The auto-compact floor, in tokens, for the model a chat's last reply
    /// ran on; `None` means that model is never compacted automatically.
    /// The rule is [`auto_compact::floor_for`]'s, with these numbers.
    pub fn floor_for(&self, model: Option<&str>) -> Option<u64> {
        let m = model.unwrap_or("").trim().to_ascii_lowercase();
        if m.starts_with("claude-sonnet-") {
            (!self.sonnet_never).then_some(self.opus_floor)
        } else if m.starts_with("claude-fable-") {
            Some(self.fable_floor)
        } else {
            Some(self.opus_floor)
        }
    }

    /// The cap as the CLI flag and his eyes read it ("2.50").
    pub fn cap_words(&self) -> String {
        format!("{:.2}", self.openrouter_cap_usd)
    }
}

/// Why `t` cannot be saved, in words; `Ok` when every field is in range.
pub fn validate(t: &Tuning) -> Result<(), String> {
    floor_ok("The Opus floor", t.opus_floor)?;
    floor_ok("The Fable floor", t.fable_floor)?;
    let cap = t.openrouter_cap_usd;
    if !cap.is_finite() || !(CAP_MIN_USD - 1e-9..=CAP_MAX_USD + 1e-9).contains(&cap) {
        return Err(format!(
            "The OpenRouter cap must be ${CAP_MIN_USD:.2} to ${CAP_MAX_USD:.2}; {} was not saved.",
            if cap.is_finite() {
                format!("${cap:.2}")
            } else {
                "that".into()
            }
        ));
    }
    if !(TURNS_MIN..=TURNS_MAX).contains(&t.openrouter_max_turns) {
        return Err(format!(
            "The turn limit must be {TURNS_MIN} to {TURNS_MAX}; {} was not saved.",
            t.openrouter_max_turns
        ));
    }
    let b = t.batch_cap_usd;
    if !b.is_finite() || !(BATCH_CAP_MIN_USD - 1e-9..=BATCH_CAP_MAX_USD + 1e-9).contains(&b) {
        return Err(format!(
            "The batch cap must be ${BATCH_CAP_MIN_USD:.2} to ${BATCH_CAP_MAX_USD:.2}; {} was not saved.",
            if b.is_finite() {
                format!("${b:.2}")
            } else {
                "that".into()
            }
        ));
    }
    let m = t.openrouter_model.trim();
    if m.is_empty() {
        return Err("The OpenRouter model cannot be empty; nothing was saved.".into());
    }
    if m.chars().any(char::is_whitespace) || !m.contains('/') {
        return Err(format!(
            "“{m}” is not an OpenRouter model id (they look like z-ai/glm-5.3); nothing was saved."
        ));
    }
    Ok(())
}

fn floor_ok(what: &str, v: u64) -> Result<(), String> {
    if v == 0 {
        return Err(format!(
            "{what} must be more than 0 tokens; it was not saved."
        ));
    }
    if v > FLOOR_MAX {
        return Err(format!(
            "{what} can be at most 1,000k tokens (no window is bigger); it was not saved."
        ));
    }
    Ok(())
}

/// The fields of a file's object, each taken only when it reads and is in
/// range; anything else stays at `base`'s value.
fn overlay(base: &Tuning, obj: &Map<String, Value>) -> Tuning {
    let mut t = base.clone();
    let mut take = |apply: &dyn Fn(&mut Tuning)| {
        let mut next = t.clone();
        apply(&mut next);
        if validate(&next).is_ok() {
            t = next;
        }
    };
    if let Some(v) = obj.get("opus_floor").and_then(Value::as_u64) {
        take(&|t| t.opus_floor = v);
    }
    if let Some(v) = obj.get("fable_floor").and_then(Value::as_u64) {
        take(&|t| t.fable_floor = v);
    }
    if let Some(v) = obj.get("sonnet_never").and_then(Value::as_bool) {
        take(&|t| t.sonnet_never = v);
    }
    if let Some(v) = obj.get("openrouter_cap_usd").and_then(Value::as_f64) {
        take(&|t| t.openrouter_cap_usd = v);
    }
    if let Some(v) = obj
        .get("openrouter_max_turns")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
    {
        take(&|t| t.openrouter_max_turns = v);
    }
    if let Some(v) = obj.get("openrouter_model").and_then(Value::as_str) {
        let v = v.trim().to_string();
        take(&|t| t.openrouter_model = v.clone());
    }
    if let Some(v) = obj.get("batch_cap_usd").and_then(Value::as_f64) {
        take(&|t| t.batch_cap_usd = v);
    }
    t
}

fn read_object(config_dir: Option<&Path>) -> Map<String, Value> {
    config_dir
        .and_then(|d| std::fs::read_to_string(d.join(FILE)).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| match v {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default()
}

/// Words for Settings when `tuning.json` exists but cannot be read as a JSON
/// object (his values are not in use then); `None` when it reads or is absent.
pub fn read_error(config_dir: Option<&Path>) -> Option<String> {
    let text = std::fs::read_to_string(config_dir?.join(FILE)).ok()?;
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(_)) => None,
        _ => Some(
            "tuning.json could not be read, so your values are not in use (the built-in ones are). Reset all rewrites it."
                .into(),
        ),
    }
}

/// His tuning in `config_dir`; the built-in value for every field the file
/// does not give in range (no folder, no file, a file that does not read).
pub fn load(config_dir: Option<&Path>) -> Tuning {
    overlay(&Tuning::default(), &read_object(config_dir))
}

/// His tuning as it is on disk now, from Nightloom's config folder. Read at
/// every use: a change takes effect at the next one, with no build.
pub fn current() -> Tuning {
    load(crate::project::config_dir().as_deref())
}

/// Save `t`: refused in words when [`validate`] refuses, nothing written.
/// Only the fields that differ from the defaults are kept; a field the file
/// holds that this build does not know (a newer build's) is left as it was.
pub fn save(config_dir: &Path, t: &Tuning) -> Result<Tuning, String> {
    static SAVE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one_at_a_time = SAVE.lock().unwrap_or_else(|e| e.into_inner());
    let mut t = t.clone();
    t.openrouter_model = t.openrouter_model.trim().to_string();
    validate(&t)?;
    let d = Tuning::default();
    let mut obj = read_object(Some(config_dir));
    let mut put = |k: &str, differs: bool, v: Value| {
        if differs {
            obj.insert(k.into(), v);
        } else {
            obj.remove(k);
        }
    };
    put(
        "opus_floor",
        t.opus_floor != d.opus_floor,
        t.opus_floor.into(),
    );
    put(
        "fable_floor",
        t.fable_floor != d.fable_floor,
        t.fable_floor.into(),
    );
    put(
        "sonnet_never",
        t.sonnet_never != d.sonnet_never,
        t.sonnet_never.into(),
    );
    put(
        "openrouter_cap_usd",
        (t.openrouter_cap_usd - d.openrouter_cap_usd).abs() > 1e-9,
        t.openrouter_cap_usd.into(),
    );
    put(
        "openrouter_max_turns",
        t.openrouter_max_turns != d.openrouter_max_turns,
        t.openrouter_max_turns.into(),
    );
    put(
        "openrouter_model",
        t.openrouter_model != d.openrouter_model,
        t.openrouter_model.clone().into(),
    );
    put(
        "batch_cap_usd",
        (t.batch_cap_usd - d.batch_cap_usd).abs() > 1e-9,
        t.batch_cap_usd.into(),
    );
    std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    let path = config_dir.join(FILE);
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = path.with_extension(format!(
        "json.{}.{}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let text = serde_json::to_string_pretty(&Value::Object(obj)).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(load(Some(config_dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "nightloom-tuning-{tag}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_defaults_are_todays_numbers() {
        let t = Tuning::default();
        assert_eq!(t.opus_floor, 150_000);
        assert_eq!(t.fable_floor, 125_000);
        assert!(t.sonnet_never);
        assert_eq!(t.cap_words(), "2.50");
        assert_eq!(t.openrouter_max_turns, 40);
        assert_eq!(t.openrouter_model, "z-ai/glm-5.3");
        assert_eq!(t.batch_cap_usd, 5.0);
        // The built-in rule and the tuned one agree on the defaults.
        for m in [
            None,
            Some("claude-opus-5-5"),
            Some("claude-fable-5-2"),
            Some("claude-sonnet-5-5"),
            Some("claude-haiku-5-5"),
        ] {
            assert_eq!(t.floor_for(m), auto_compact::floor_for(m), "{m:?}");
        }
    }

    /// The check the spec asks for: a value written to the file is the
    /// value the next use reads — no rebuild, no restart, no cache.
    #[test]
    fn a_changed_value_is_used_at_the_next_read() {
        let d = dir("live");
        assert_eq!(
            load(Some(&d)).floor_for(Some("claude-opus-5-5")),
            Some(150_000)
        );
        let t = Tuning {
            opus_floor: 200_000,
            openrouter_max_turns: 12,
            ..Tuning::default()
        };
        save(&d, &t).unwrap();
        let now = load(Some(&d));
        assert_eq!(now.floor_for(Some("claude-opus-5-5")), Some(200_000));
        assert_eq!(now.floor_for(None), Some(200_000));
        assert_eq!(now.floor_for(Some("claude-fable-5-2")), Some(125_000));
        assert_eq!(now.openrouter_max_turns, 12);
        // Written by hand (another process, an editor): read the same way.
        std::fs::write(
            d.join(FILE),
            r#"{"fable_floor": 90000, "sonnet_never": false}"#,
        )
        .unwrap();
        let now = load(Some(&d));
        assert_eq!(now.floor_for(Some("claude-fable-5-2")), Some(90_000));
        assert_eq!(now.floor_for(Some("claude-opus-5-5")), Some(150_000));
        assert_eq!(now.floor_for(Some("claude-sonnet-5-5")), Some(150_000));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_his_changes_are_on_disk_and_reset_removes_them() {
        let d = dir("diff");
        save(
            &d,
            &Tuning {
                openrouter_cap_usd: 1.0,
                ..Tuning::default()
            },
        )
        .unwrap();
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(d.join(FILE)).unwrap()).unwrap();
        assert_eq!(v, serde_json::json!({ "openrouter_cap_usd": 1.0 }));
        save(&d, &Tuning::default()).unwrap();
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(d.join(FILE)).unwrap()).unwrap();
        assert_eq!(v, serde_json::json!({}));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_bad_value_is_refused_in_words_and_never_saved() {
        let d = dir("bad");
        let base = Tuning::default();
        let cases = [
            Tuning {
                opus_floor: 0,
                ..base.clone()
            },
            Tuning {
                fable_floor: 0,
                ..base.clone()
            },
            Tuning {
                opus_floor: 2_000_000,
                ..base.clone()
            },
            Tuning {
                openrouter_cap_usd: 0.05,
                ..base.clone()
            },
            Tuning {
                openrouter_cap_usd: 250.0,
                ..base.clone()
            },
            Tuning {
                openrouter_cap_usd: -1.0,
                ..base.clone()
            },
            Tuning {
                openrouter_cap_usd: f64::NAN,
                ..base.clone()
            },
            Tuning {
                openrouter_max_turns: 0,
                ..base.clone()
            },
            Tuning {
                batch_cap_usd: 500.0,
                ..base.clone()
            },
            Tuning {
                batch_cap_usd: 0.0,
                ..base.clone()
            },
            Tuning {
                openrouter_max_turns: 201,
                ..base.clone()
            },
            Tuning {
                openrouter_model: "  ".into(),
                ..base.clone()
            },
            Tuning {
                openrouter_model: "glm 5".into(),
                ..base.clone()
            },
        ];
        for t in cases {
            let e = save(&d, &t).unwrap_err();
            assert!(
                e.contains("not saved") || e.contains("nothing was saved"),
                "{e}"
            );
            assert!(!d.join(FILE).exists(), "{t:?} wrote the file");
        }
        assert!(
            validate(&Tuning {
                openrouter_cap_usd: 0.10,
                ..base.clone()
            })
            .is_ok()
        );
        assert!(
            validate(&Tuning {
                openrouter_max_turns: 200,
                ..base
            })
            .is_ok()
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_corrupt_file_is_reported_in_words_and_a_good_one_is_not() {
        let d = dir("readerr");
        assert_eq!(read_error(Some(&d)), None);
        assert_eq!(read_error(None), None);
        std::fs::write(d.join(FILE), r#"{"opus_floor": 200000}"#).unwrap();
        assert_eq!(read_error(Some(&d)), None);
        std::fs::write(d.join(FILE), "{not json").unwrap();
        let e = read_error(Some(&d)).unwrap();
        assert!(
            e.contains("could not be read") && e.contains("not in use"),
            "{e}"
        );
        std::fs::write(d.join(FILE), "[1]").unwrap();
        assert!(read_error(Some(&d)).is_some());
        // Reset all (a save of the defaults) rewrites it.
        save(&d, &Tuning::default()).unwrap();
        assert_eq!(read_error(Some(&d)), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn saves_from_many_threads_leave_a_readable_file_and_no_temp_files() {
        let d = dir("threads");
        let hs: Vec<_> = (0..8u64)
            .map(|i| {
                let d = d.clone();
                std::thread::spawn(move || {
                    save(
                        &d,
                        &Tuning {
                            opus_floor: 100_000 + i * 1000,
                            ..Tuning::default()
                        },
                    )
                    .unwrap();
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        assert_eq!(read_error(Some(&d)), None);
        let left: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, [FILE]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_or_corrupt_file_reads_as_the_defaults_field_by_field() {
        assert_eq!(load(None), Tuning::default());
        let d = dir("corrupt");
        assert_eq!(load(Some(&d)), Tuning::default());
        std::fs::write(d.join(FILE), "{not json").unwrap();
        assert_eq!(load(Some(&d)), Tuning::default());
        std::fs::write(d.join(FILE), "[1,2]").unwrap();
        assert_eq!(load(Some(&d)), Tuning::default());
        // One bad field does not cost the good ones; a newer build's field
        // is ignored here and kept on the next save.
        std::fs::write(
            d.join(FILE),
            r#"{"opus_floor": -5, "openrouter_max_turns": 30, "openrouter_cap_usd": "lots", "from_a_newer_build": 7}"#,
        )
        .unwrap();
        let t = load(Some(&d));
        assert_eq!(t.opus_floor, 150_000);
        assert_eq!(t.openrouter_max_turns, 30);
        assert_eq!(t.openrouter_cap_usd, 2.5);
        save(&d, &t).unwrap();
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(d.join(FILE)).unwrap()).unwrap();
        assert_eq!(v["from_a_newer_build"], 7);
        assert_eq!(v["openrouter_max_turns"], 30);
        let _ = std::fs::remove_dir_all(&d);
    }
}
