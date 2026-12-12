//! Saved routines (#124): a job Ask did once ("make the weekly report"), kept by name and run
//! again later. Kept in `%APPDATA%\Teko\routines.json`. A routine stores the request and the
//! steps that worked; a replay is a new Ask run with those steps as a hint, so it still adapts
//! to a screen that changed.

use serde::{Deserialize, Serialize};

pub const MAX: usize = 50;
const MAX_NAME: usize = 60;
const MAX_STEPS: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Routine {
    pub name: String,
    pub goal: String,
    #[serde(default)]
    pub steps: Vec<String>,
}

fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The routine a spoken name means: the whole name, else the only one it starts.
pub fn find<'a>(list: &'a [Routine], name: &str) -> Option<&'a Routine> {
    let want = fold(name);
    if want.is_empty() {
        return None;
    }
    if let Some(r) = list.iter().find(|r| fold(&r.name) == want) {
        return Some(r);
    }
    let mut starts = list.iter().filter(|r| fold(&r.name).starts_with(&want));
    match (starts.next(), starts.next()) {
        (Some(r), None) => Some(r),
        _ => None,
    }
}

/// Saves (or replaces, by name) a routine. Err when the name is empty.
pub fn save(
    list: &mut Vec<Routine>,
    name: &str,
    goal: &str,
    steps: &[String],
) -> Result<(), String> {
    let name: String = name.trim().chars().take(MAX_NAME).collect();
    if fold(&name).is_empty() {
        return Err(crate::i18n::t("eng.routine.need_name"));
    }
    list.retain(|r| fold(&r.name) != fold(&name));
    list.push(Routine {
        name,
        goal: goal.trim().to_string(),
        steps: steps.iter().take(MAX_STEPS).cloned().collect(),
    });
    if list.len() > MAX {
        list.remove(0);
    }
    Ok(())
}

/// What a replay asks Ask to do: the request, with the steps that worked last time.
pub fn goal_with_hint(r: &Routine) -> String {
    if r.steps.is_empty() {
        return r.goal.clone();
    }
    format!(
        "{}\n(Last time this was done with these steps, in order: {}. Do the same unless the screen shows something else is needed.)",
        r.goal,
        r.steps.join("; ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routines_are_saved_by_name_found_and_replayed_with_their_steps() {
        let mut list = Vec::new();
        save(
            &mut list,
            " Weekly report ",
            "make the weekly report",
            &["Open Excel".into(), "Type the totals".into()],
        )
        .unwrap();
        save(&mut list, "Morning", "open my mail and calendar", &[]).unwrap();
        assert!(save(&mut list, "  ", "x", &[]).is_err());
        assert_eq!(
            find(&list, "weekly report").unwrap().goal,
            "make the weekly report"
        );
        assert_eq!(find(&list, "week").unwrap().name, "Weekly report");
        assert!(find(&list, "evening").is_none());
        assert_eq!(
            goal_with_hint(find(&list, "morning").unwrap()),
            "open my mail and calendar"
        );
        assert_eq!(
            goal_with_hint(&list[0]),
            "make the weekly report\n(Last time this was done with these steps, in order: Open Excel; Type the totals. Do the same unless the screen shows something else is needed.)"
        );
        // The same name replaces; two that start alike are not guessed.
        save(&mut list, "weekly REPORT", "new goal", &[]).unwrap();
        assert_eq!(list.len(), 2);
        save(&mut list, "Weekly backup", "copy files", &[]).unwrap();
        assert!(find(&list, "weekly").is_none());
    }
}
