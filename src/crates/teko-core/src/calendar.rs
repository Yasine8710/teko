//! The person's calendar for Conversations (#149): busy times read from a private iCal (.ics)
//! address, so Teko can answer "are you free Friday at 8?" from it. Only start and end times are
//! kept: titles, places and people never leave the parser, so they never reach the AI.
//!
//! Times are "local seconds": the wall-clock time where the person is, counted like Unix
//! seconds (as if the clock were UTC). UTC times in the file get the PC's offset; times with a
//! TZID are taken as local.
//! shortcut: TZID is not converted, so an event from another time zone shows at its own clock
//! time; convert with a zone table if people use calendars across zones.

const DAY: i64 = 86_400;

/// One busy stretch, in local seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Busy {
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// (year, month, day) for days since 1970-01-01.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 {
            yoe + era * 400 + 1
        } else {
            yoe + era * 400
        },
        m,
        d,
    )
}

/// 0 = Monday ... 6 = Sunday.
fn weekday(days: i64) -> i64 {
    (days + 3).rem_euclid(7) // 1970-01-01 was a Thursday
}

/// "20261205T090000Z", "20261205T090000" or "20261205": (local seconds, all day).
fn parse_time(v: &str, offset_s: i64) -> Option<(i64, bool)> {
    let v = v.trim();
    let num = |a: usize, b: usize| v.get(a..b)?.parse::<i64>().ok();
    let days = days_from_civil(num(0, 4)?, num(4, 6)?, num(6, 8)?);
    if v.len() == 8 {
        return Some((days * DAY, true));
    }
    if v.as_bytes().get(8) != Some(&b'T') {
        return None;
    }
    let t = days * DAY + num(9, 11)? * 3600 + num(11, 13)? * 60 + num(13, 15)?;
    Some((if v.ends_with('Z') { t + offset_s } else { t }, false))
}

/// The lines of an .ics file with folded lines joined.
fn unfold(ics: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in ics.lines() {
        match (
            l.strip_prefix(' ').or_else(|| l.strip_prefix('\t')),
            out.last_mut(),
        ) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => out.push(l.to_string()),
        }
    }
    out
}

#[derive(Default)]
struct Event {
    start: Option<(i64, bool)>,
    end: Option<(i64, bool)>,
    duration: Option<i64>,
    rrule: Option<String>,
    exdates: Vec<i64>,
    skip: bool,
}

/// "PT1H30M", "P1D": seconds.
fn parse_duration(v: &str) -> Option<i64> {
    let v = v.trim().strip_prefix('P')?;
    let (mut total, mut n) = (0i64, 0i64);
    for c in v.chars() {
        match c {
            '0'..='9' => n = n * 10 + c.to_digit(10)? as i64,
            'T' => {}
            'W' => (total, n) = (total + n * 7 * DAY, 0),
            'D' => (total, n) = (total + n * DAY, 0),
            'H' => (total, n) = (total + n * 3600, 0),
            'M' => (total, n) = (total + n * 60, 0),
            'S' => (total, n) = (total + n, 0),
            _ => return None,
        }
    }
    Some(total)
}

/// Every busy stretch that overlaps [from, to) (local seconds), sorted.
pub fn busy(ics: &str, offset_s: i64, from: i64, to: i64) -> Vec<Busy> {
    let mut out = Vec::new();
    let mut ev: Option<Event> = None;
    for line in unfold(ics) {
        let Some((head, value)) = line.split_once(':') else {
            continue;
        };
        let name = head.split(';').next().unwrap_or("").to_ascii_uppercase();
        match (name.as_str(), ev.as_mut()) {
            ("BEGIN", _) if value.trim() == "VEVENT" => ev = Some(Event::default()),
            ("END", Some(_)) if value.trim() == "VEVENT" => {
                if let Some(e) = ev.take() {
                    expand(&e, from, to, &mut out);
                }
            }
            ("DTSTART", Some(e)) => e.start = parse_time(value, offset_s),
            ("DTEND", Some(e)) => e.end = parse_time(value, offset_s),
            ("DURATION", Some(e)) => e.duration = parse_duration(value),
            ("RRULE", Some(e)) => e.rrule = Some(value.trim().to_ascii_uppercase()),
            ("EXDATE", Some(e)) => e.exdates.extend(
                value
                    .split(',')
                    .filter_map(|v| parse_time(v, offset_s).map(|t| t.0)),
            ),
            // An edited occurrence of a repeating event: the repeat already covers its day.
            // shortcut: a moved occurrence keeps its old time too; read RECURRENCE-ID per UID if it matters.
            ("RECURRENCE-ID", Some(e)) => e.skip = true,
            ("STATUS", Some(e)) if value.trim().eq_ignore_ascii_case("CANCELLED") => e.skip = true,
            ("TRANSP", Some(e)) if value.trim().eq_ignore_ascii_case("TRANSPARENT") => {
                e.skip = true
            }
            _ => {}
        }
    }
    out.sort_by_key(|b| b.start);
    out
}

/// The occurrences of one event within [from, to).
fn expand(e: &Event, from: i64, to: i64, out: &mut Vec<Busy>) {
    let Some((start, all_day)) = e.start else {
        return;
    };
    if e.skip {
        return;
    }
    let len = match (e.end, e.duration) {
        (Some((end, _)), _) if end > start => end - start,
        (_, Some(d)) if d > 0 => d,
        _ if all_day => DAY,
        _ => 0,
    };
    let mut push = |s: i64| {
        if s < to && s + len.max(1) > from && !e.exdates.contains(&s) {
            out.push(Busy {
                start: s,
                end: s + len,
                all_day,
            });
        }
    };
    let Some(rule) = &e.rrule else {
        push(start);
        return;
    };
    let part = |k: &str| {
        rule.split(';')
            .find_map(|p| p.strip_prefix(k)?.strip_prefix('='))
            .map(str::to_string)
    };
    let interval = part("INTERVAL")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);
    let count = part("COUNT").and_then(|v| v.parse::<i64>().ok());
    let until = part("UNTIL").and_then(|v| parse_time(&v, 0)).map(|t| t.0);
    const DAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    let byday: Vec<i64> = part("BYDAY")
        .map(|v| {
            v.split(',')
                .filter_map(|d| DAYS.iter().position(|x| d.ends_with(x)))
                .map(|i| i as i64)
                .collect()
        })
        .unwrap_or_default();
    let (d0, tod) = (start.div_euclid(DAY), start.rem_euclid(DAY));
    let (y0, m0, dd0) = civil_from_days(d0);
    let monday0 = d0 - weekday(d0);
    let freq = part("FREQ").unwrap_or_default();
    let mut seen = 0i64;
    // Walk day by day from the first one: COUNT needs every earlier occurrence counted.
    for d in d0..=to.div_euclid(DAY) {
        let (y, m, dd) = civil_from_days(d);
        let hit = match freq.as_str() {
            "DAILY" => (d - d0) % interval == 0,
            "WEEKLY" => {
                let on_day = if byday.is_empty() {
                    weekday(d) == weekday(d0)
                } else {
                    byday.contains(&weekday(d))
                };
                on_day && ((d - weekday(d) - monday0) / 7) % interval == 0
            }
            "MONTHLY" => dd == dd0 && ((y - y0) * 12 + m - m0) % interval == 0,
            "YEARLY" => m == m0 && dd == dd0 && (y - y0) % interval == 0,
            _ => d == d0,
        };
        if !hit {
            continue;
        }
        let s = d * DAY + tod;
        if until.is_some_and(|u| s > u) || count.is_some_and(|c| seen >= c) {
            break;
        }
        seen += 1;
        push(s);
    }
}

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// "Fri 5 Dec".
fn day_name(days: i64) -> String {
    let (_, m, d) = civil_from_days(days);
    format!(
        "{} {d} {}",
        WEEKDAYS[weekday(days) as usize],
        MONTHS[(m - 1) as usize]
    )
}

fn hhmm(t: i64) -> String {
    let s = t.rem_euclid(DAY);
    format!("{:02}:{:02}", s / 3600, s % 3600 / 60)
}

/// What the AI is told, with the rule for availability questions: the busy times of the next
/// `days` days from `now` (local seconds).
pub fn for_ai(busy: &[Busy], now: i64, days: i64) -> String {
    let mut s = format!(
        "\nThe owner's calendar (local time; today is {} {}). Busy in the next {days} days:",
        day_name(now.div_euclid(DAY)),
        hhmm(now)
    );
    if busy.is_empty() {
        s.push_str(" nothing booked.");
    }
    for b in busy {
        let day = day_name(b.start.div_euclid(DAY));
        if b.all_day {
            s.push_str(&format!("\n- {day}, all day"));
        } else {
            s.push_str(&format!("\n- {day} {}-{}", hhmm(b.start), hhmm(b.end)));
        }
    }
    s.push_str(
        "\nIf they ask whether the owner is free at some time, answer from this calendar: busy then means the owner has something then; free means the owner looks free then. Never accept, confirm or book anything: send a short holding reply and put the request in ask_person.",
    );
    s
}

/// A calendar address: https (webcal is the same address over https). None when it is not one.
pub fn ics_url(url: &str) -> Option<String> {
    let u = url.trim();
    let u = match u.strip_prefix("webcal://") {
        Some(rest) => format!("https://{rest}"),
        None => u.to_string(),
    };
    (u.starts_with("https://") && u.len() > 12 && !u.contains(char::is_whitespace)).then_some(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i64, m: i64, d: i64, h: i64, min: i64) -> i64 {
        days_from_civil(y, m, d) * DAY + h * 3600 + min * 60
    }

    const ICS: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:Dentist (secret)\r\nDTSTART:20261205T080000Z\r\nDTEND:20261205T090000Z\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nDTSTART;TZID=Africa/Tunis:20261207T100000\r\nDURATION:PT1H30M\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=3\r\nEXDATE;TZID=Africa/Tunis:20261209T100000\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20261206\r\nDTEND;VALUE=DATE:20261207\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nDTSTART:20261205T150000\r\nDTEND:20261205T160000\r\nSTATUS:CANCELLED\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nDTSTART:20261205T170000\r\nDTEND:20261205T180000\r\nTRANSP:TRANSPARENT\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nDTSTART:20250101T070000\r\nDTEND:20250101T073000\r\nRRULE:FREQ=DAILY;INTERVAL=2;UNTIL=20261206T000000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn dates_round_trip() {
        for d in [-1000, 0, 19_000, 20_793, 30_000] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(weekday(days_from_civil(2026, 12, 4)), 4, "a Friday");
    }

    #[test]
    fn busy_times_come_from_events_repeats_and_all_day() {
        let (from, to) = (at(2026, 12, 4, 0, 0), at(2026, 12, 11, 0, 0));
        let b = busy(ICS, 3600, from, to);
        let starts: Vec<(i64, bool)> = b.iter().map(|b| (b.start, b.all_day)).collect();
        assert_eq!(
            starts,
            [
                (at(2026, 12, 4, 7, 0), false), // every other day at 07:00, until Dec 6
                (at(2026, 12, 5, 9, 0), false), // 08:00Z at UTC+1
                (at(2026, 12, 6, 0, 0), true),
                (at(2026, 12, 7, 10, 0), false), // Mon; Wed 9 is excluded, Mon 14 is later
            ]
        );
        assert_eq!(b[3].end - b[3].start, 5400);
    }

    #[test]
    fn the_ai_sees_only_times_never_titles() {
        let now = at(2026, 12, 4, 14, 5);
        let b = busy(ICS, 3600, now, now + 7 * DAY);
        let t = for_ai(&b, now, 7);
        assert!(t.contains("today is Fri 4 Dec 14:05"));
        assert!(t.contains("- Sat 5 Dec 09:00-10:00"));
        assert!(t.contains("- Sun 6 Dec, all day"));
        assert!(t.contains("- Mon 7 Dec 10:00-11:30"));
        assert!(!t.contains("Dentist"));
        assert!(for_ai(&[], now, 7).contains("nothing booked"));
    }

    #[test]
    fn calendar_addresses_are_https_only() {
        assert_eq!(
            ics_url(" webcal://p.example.com/cal.ics ").as_deref(),
            Some("https://p.example.com/cal.ics")
        );
        assert!(ics_url("http://x.example.com/a.ics").is_none());
        assert!(ics_url("https://a b").is_none());
    }
}
