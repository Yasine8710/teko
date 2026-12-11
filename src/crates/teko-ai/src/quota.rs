//! When a used-up AI quota comes back (#191): a 429 names it, Teko says it in local time.

use serde_json::Value;
use std::sync::OnceLock;

const DAY: i64 = 86_400;
const HOUR: i64 = 3_600;

/// When the quota is back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaBack {
    /// Unix seconds.
    pub at: u64,
    /// The day's free quota ran out (Gemini resets it at midnight Pacific time), not a
    /// per-minute limit.
    pub daily: bool,
}

/// What a 429 body says about the reset: a per-day quota comes back at the next midnight Pacific
/// time (Google's documented reset), a per-minute one after the `retryDelay` it names.
pub(crate) fn back(body: &str, now: u64) -> Option<QuotaBack> {
    if body.to_ascii_lowercase().contains("perday") {
        return Some(QuotaBack {
            at: next_pacific_midnight(now as i64) as u64,
            daily: true,
        });
    }
    let v: Value = serde_json::from_str(body).ok()?;
    v["error"]["details"]
        .as_array()?
        .iter()
        .find_map(|d| {
            d["retryDelay"]
                .as_str()?
                .strip_suffix('s')?
                .parse::<f64>()
                .ok()
        })
        .map(|secs| QuotaBack {
            at: now + secs.ceil().max(0.0) as u64,
            daily: false,
        })
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn year_of(days: i64) -> i64 {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    yoe + era * 400 + i64::from(mp >= 10)
}

/// The day of the `n`th Sunday of month `m` (days since 1970-01-01, a Thursday).
fn nth_sunday(y: i64, m: i64, n: i64) -> i64 {
    let first = days_from_civil(y, m, 1);
    first + (7 - (first + 4).rem_euclid(7)) % 7 + 7 * (n - 1)
}

/// Pacific time's offset from UTC at `t`: daylight time from the second Sunday of March 2:00
/// to the first Sunday of November 2:00 (US rules since 2007).
fn pacific_offset(t: i64) -> i64 {
    let y = year_of(t.div_euclid(DAY));
    let start = nth_sunday(y, 3, 2) * DAY + 10 * HOUR;
    let end = nth_sunday(y, 11, 1) * DAY + 9 * HOUR;
    if (start..end).contains(&t) {
        -7 * HOUR
    } else {
        -8 * HOUR
    }
}

pub(crate) fn next_pacific_midnight(now: i64) -> i64 {
    let day = (now + pacific_offset(now)).div_euclid(DAY) + 1;
    let guess = day * DAY - pacific_offset(now);
    day * DAY - pacific_offset(guess)
}

/// When the last refused request said the quota comes back. shortcut: one value for the whole
/// app (the person's one key); keep it per provider if several keys are ever used at once.
static LAST: std::sync::Mutex<Option<QuotaBack>> = std::sync::Mutex::new(None);

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Called with every 429 body: keeps when it comes back, when the body says.
pub(crate) fn note(body: &str) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = back(body, now_secs());
}

/// When the used-up quota comes back, if the last refusal said so and that time is still ahead.
pub fn last_back() -> Option<QuotaBack> {
    let b = *LAST.lock().unwrap_or_else(|e| e.into_inner());
    b.filter(|b| b.at > now_secs())
}

static LOCAL_CLOCK: OnceLock<fn() -> i64> = OnceLock::new();

/// Lets messages name a local time: `f` gives the local seconds since midnight. Without it,
/// times are in UTC.
pub fn set_local_clock(f: fn() -> i64) {
    let _ = LOCAL_CLOCK.set(f);
}

/// `at` as local HH:MM (rounded up to the minute), from the local and UTC clocks now.
pub(crate) fn hhmm(at: u64, now: u64, local_now: i64) -> String {
    let mut off = local_now - (now as i64).rem_euclid(DAY);
    if off > 14 * HOUR {
        off -= DAY;
    } else if off < -12 * HOUR {
        off += DAY;
    }
    let mins = ((at as i64 + off).rem_euclid(DAY) + 59) / 60 % 1440;
    format!("{:02}:{:02}", mins / 60, mins % 60)
}

pub(crate) fn local_hhmm(at: u64) -> String {
    let now = now_secs();
    let local = LOCAL_CLOCK
        .get()
        .map_or((now as i64).rem_euclid(DAY), |f| f());
    hhmm(at, now, local)
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-07 12:00 UTC (winter) and 2026-07-01 12:00 UTC (summer).
    const WINTER: i64 = 1_796_644_800;
    const SUMMER: i64 = 1_782_907_200;

    #[test]
    fn the_free_day_comes_back_at_midnight_pacific() {
        assert_eq!(days_from_civil(2026, 12, 7) * DAY + 12 * HOUR, WINTER);
        assert_eq!(days_from_civil(2026, 7, 1) * DAY + 12 * HOUR, SUMMER);
        // PST: Dec 8 00:00 = 08:00 UTC; PDT: Jul 2 00:00 = 07:00 UTC.
        assert_eq!(next_pacific_midnight(WINTER), WINTER + 20 * HOUR);
        assert_eq!(next_pacific_midnight(SUMMER), SUMMER + 19 * HOUR);
        // 2026: daylight time from March 8 to November 1.
        assert_eq!(nth_sunday(2026, 3, 2), days_from_civil(2026, 3, 8));
        assert_eq!(nth_sunday(2026, 11, 1), days_from_civil(2026, 11, 1));
    }

    #[test]
    fn a_429_body_names_when_it_comes_back() {
        let daily = r#"{"error":{"code":429,"status":"RESOURCE_EXHAUSTED","details":[{"@type":"type.googleapis.com/google.rpc.QuotaFailure","violations":[{"quotaId":"GenerateRequestsPerDayPerProjectPerModel-FreeTier"}]},{"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"20s"}]}}"#;
        let now = WINTER as u64;
        assert_eq!(
            back(daily, now),
            Some(QuotaBack {
                at: now + 20 * 3600,
                daily: true
            })
        );
        let minute = daily.replace("PerDay", "PerMinute");
        assert_eq!(
            back(&minute, now),
            Some(QuotaBack {
                at: now + 20,
                daily: false
            })
        );
        assert_eq!(back("{}", now), None);
        assert_eq!(back("not json", now), None);
    }

    #[test]
    fn the_message_names_the_time_in_the_language() {
        let at = now_secs() + 3600;
        let daily = crate::quota_message(Some(QuotaBack { at, daily: true }), "fr");
        assert!(
            daily.starts_with("Tu as utilisé l'IA gratuite du jour. Elle revient à "),
            "{daily}"
        );
        assert!(daily.contains(&local_hhmm(at)));
        let minute = crate::quota_message(Some(QuotaBack { at, daily: false }), "en");
        assert!(minute.starts_with("You hit the AI's per-minute limit. Try again at "));
        assert!(crate::quota_message(None, "de").contains("Limit"));
    }

    #[test]
    fn times_are_local() {
        let now = WINTER as u64; // 12:00 UTC
        let at = now + 20 * 3600; // 08:00 UTC
        assert_eq!(hhmm(at, now, 12 * HOUR), "08:00");
        assert_eq!(hhmm(at, now, 13 * HOUR), "09:00"); // Paris
        assert_eq!(hhmm(at, now, 4 * HOUR), "00:00"); // Los Angeles
        assert_eq!(hhmm(at, now, 1800), "20:30"); // UTC-11:30: the day before
        assert_eq!(hhmm(now + 20, now, 12 * HOUR), "12:01");
    }
}
