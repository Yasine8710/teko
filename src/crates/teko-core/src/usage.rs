//! Today's AI use per provider (#78): requests and estimated tokens, kept on this PC only in
//! `%APPDATA%\Teko\usage.json`. Nothing leaves the PC. Google does not publish fixed free-tier
//! numbers (they depend on the project and show in AI Studio), so the warning uses a daily
//! request limit the person types in.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Warn when today's requests reach this share of the limit.
pub const WARN_SHARE: f64 = 0.8;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    pub requests: u64,
    /// Estimated: about 4 characters per token, text in and out.
    pub tokens: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    /// YYYY-MM-DD (UTC) the counts belong to.
    pub day: String,
    pub per: BTreeMap<String, Count>,
    /// The day the near-limit warning was last shown, so it shows once a day.
    pub warned: String,
}

pub fn default_path() -> PathBuf {
    crate::settings::default_path().with_file_name("usage.json")
}

pub fn load(path: &Path) -> Usage {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, u: &Usage) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(u)?)?;
    std::fs::rename(tmp, path)
}

/// Tokens for `chars` characters of text, rounded up.
pub fn estimate_tokens(chars: usize) -> u64 {
    (chars as u64).div_ceil(4)
}

impl Usage {
    /// Counts one request; a new day starts from zero.
    pub fn record(&mut self, today: &str, provider: &str, chars: usize) {
        if self.day != today {
            self.day = today.to_string();
            self.per.clear();
        }
        let c = self.per.entry(provider.to_string()).or_default();
        c.requests += 1;
        c.tokens += estimate_tokens(chars);
    }

    /// Today's counts (empty when the file is from another day).
    pub fn today(&self, today: &str) -> BTreeMap<String, Count> {
        if self.day == today {
            self.per.clone()
        } else {
            BTreeMap::new()
        }
    }

    /// True once per day, when `provider` reaches the warning share of `limit` requests.
    pub fn should_warn(&mut self, today: &str, provider: &str, limit: u32) -> bool {
        if limit == 0 || self.warned == today {
            return false;
        }
        let used = self.today(today).get(provider).map_or(0, |c| c.requests);
        if used as f64 >= f64::from(limit) * WARN_SHARE {
            self.warned = today.to_string();
            return true;
        }
        false
    }
}

/// YYYY-MM-DD for a count of days since 1970-01-01 (Howard Hinnant's civil-from-days).
pub fn civil_date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Today's date in UTC.
pub fn today_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    civil_date((secs / 86_400) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_add_up_per_provider_and_reset_on_a_new_day() {
        let mut u = Usage::default();
        u.record("2026-12-01", "gemini", 400);
        u.record("2026-12-01", "gemini", 3);
        u.record("2026-12-01", "openai", 8);
        let t = u.today("2026-12-01");
        assert_eq!(
            t["gemini"],
            Count {
                requests: 2,
                tokens: 101
            }
        );
        assert_eq!(t["openai"].requests, 1);
        assert!(u.today("2026-12-02").is_empty());
        u.record("2026-12-02", "openai", 0);
        assert_eq!(u.today("2026-12-02").len(), 1);
    }

    #[test]
    fn the_warning_shows_once_a_day_at_the_share_and_never_without_a_limit() {
        let mut u = Usage::default();
        for _ in 0..7 {
            u.record("d1", "gemini", 1);
        }
        assert!(!u.should_warn("d1", "gemini", 10), "7 of 10 is under 80%");
        u.record("d1", "gemini", 1);
        assert!(!u.should_warn("d1", "gemini", 0), "no limit set");
        assert!(u.should_warn("d1", "gemini", 10));
        assert!(!u.should_warn("d1", "gemini", 10), "once a day");
        assert!(!u.should_warn("d1", "openai", 1));
    }

    #[test]
    fn counts_survive_a_restart() {
        let p = std::env::temp_dir().join(format!("teko-usage-{}.json", std::process::id()));
        let mut u = Usage::default();
        u.record("2026-12-01", "gemini", 40);
        save(&p, &u).unwrap();
        assert_eq!(load(&p), u);
        let _ = std::fs::remove_file(&p);
        assert_eq!(load(&p), Usage::default());
    }

    #[test]
    fn dates_are_right() {
        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(20_788), "2026-12-01");
        assert_eq!(civil_date(11_016), "2000-02-29");
    }
}
