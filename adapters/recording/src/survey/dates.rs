//! Masks the dates and times a screen showed when it was recorded.
//!
//! The recorder turns a run of digits into `{n}` in a text, but a month or a
//! weekday stays, and a control's name or a table's header stays as shown.
//! A date or time on screen is the moment the pass ran, never the screen's
//! behaviour, so the brief never carries one into a criterion: a date reads
//! `{date}` and a time of day or a time relative to now reads `{time}`.
//!
//! A date is a numeric one, `2026-12-23` or `{n}/{n}/{n}` but no version `1.2.3`, or a month's name
//! beside a number, `23 December 2026` or `Dec {n}, {n}`, with any weekday
//! leading it. A time is `10:15`, `{n}:{n} pm`, or `{n} minutes ago`. A
//! month's name with no number beside it, such as `May`, stays a word.

use super::Read;

pub const DATE: &str = "{date}";
pub const TIME: &str = "{time}";

const MONTHS: [&str; 25] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "jan",
    "feb",
    "mar",
    "apr",
    "jun",
    "jul",
    "aug",
    "sep",
    "sept",
    "oct",
    "nov",
    "dec",
    "febr",
];

const WEEKDAYS: [&str; 17] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "mon",
    "tue",
    "tues",
    "wed",
    "thu",
    "thur",
    "thurs",
    "fri",
    "sat",
    "sun",
];

const UNITS: [&str; 18] = [
    "second", "seconds", "sec", "secs", "minute", "minutes", "min", "mins", "hour", "hours", "hr",
    "hrs", "day", "days", "week", "weeks", "month", "months",
];

// Masks every text of every recording a brief quotes: scenario titles,
// texts, controls' names, tables' names and headers, and the names and
// labels a step's target carries.
pub fn mask(reads: &mut [Read]) {
    for read in reads {
        for scenario in &mut read.recording.scenarios {
            masked(&mut scenario.title_masked);
            for step in &mut scenario.steps {
                step.texts.iter_mut().for_each(masked);
                for control in &mut step.controls {
                    masked(&mut control.name);
                }
                for table in &mut step.tables {
                    masked(&mut table.name);
                    table.headers.iter_mut().for_each(masked);
                    for column in &mut table.columns {
                        masked(&mut column.header);
                    }
                }
                if let Some(target) = &mut step.action.target {
                    for name in [&mut target.name, &mut target.label].into_iter().flatten() {
                        masked(name);
                    }
                }
            }
        }
    }
}

fn masked(text: &mut String) {
    if let Some(masked) = scrub(text) {
        *text = masked;
    }
}

// `text` with its dates and times masked, `None` where it holds none, so a
// text with none keeps its spacing as recorded.
pub fn scrub(text: &str) -> Option<String> {
    let tokens: Vec<Token<'_>> = text.split_whitespace().map(Token::new).collect();
    let mut spans: Vec<(usize, usize, &str)> = Vec::new();
    let mut at = 0;
    while at < tokens.len() {
        let found = numeric(&tokens, at)
            .or_else(|| clock(&tokens, at))
            .or_else(|| named(&tokens, at))
            .or_else(|| relative(&tokens, at));
        match found {
            Some((start, end, mask)) => {
                // a span reaching back takes the weekday or number before it
                // from the span before, which then ends earlier
                while spans.last().is_some_and(|(_, last, _)| *last >= start) {
                    spans.pop();
                }
                spans.push((start, end, mask));
                at = end + 1;
            }
            None => at += 1,
        }
    }
    if spans.is_empty() {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    let mut next = 0;
    for (start, end, mask) in spans {
        out.extend(tokens[next..start].iter().map(|token| token.raw.to_owned()));
        out.push(format!("{}{mask}{}", tokens[start].lead, tokens[end].trail));
        next = end + 1;
    }
    out.extend(tokens[next..].iter().map(|token| token.raw.to_owned()));
    Some(out.join(" "))
}

// A whitespace-separated word as shown, and its core without the
// punctuation around it.
struct Token<'t> {
    raw: &'t str,
    lead: &'t str,
    core: &'t str,
    trail: &'t str,
}

impl<'t> Token<'t> {
    fn new(raw: &'t str) -> Self {
        let edge =
            |char: char| matches!(char, ',' | '.' | ';' | '(' | ')' | '"' | '\'' | '[' | ']');
        let core = raw.trim_start_matches(edge);
        let lead = &raw[..raw.len() - core.len()];
        let trimmed = core.trim_end_matches(edge);
        let trail = &core[trimmed.len()..];
        Self {
            raw,
            lead,
            core: trimmed,
            trail,
        }
    }

    fn lower(&self) -> String {
        self.core.to_lowercase()
    }

    fn number(&self) -> bool {
        number(self.core)
    }

    fn month(&self) -> bool {
        MONTHS.contains(&self.lower().as_str())
    }

    fn weekday(&self) -> bool {
        WEEKDAYS.contains(&self.lower().as_str())
    }
}

// `2026`, `{n}`, or a day with its ordinal, `23rd`.
fn number(text: &str) -> bool {
    let text = ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|suffix| text.strip_suffix(suffix))
        .filter(|stem| !stem.is_empty())
        .unwrap_or(text);
    text == "{n}" || (!text.is_empty() && text.chars().all(|char| char.is_ascii_digit()))
}

// A numeric date in one word, `2026-12-23`, `{n}/{n}/{n}`, or one with its
// time, `2026-12-23T10:15`, with any weekday before it.
fn numeric(tokens: &[Token<'_>], at: usize) -> Option<(usize, usize, &'static str)> {
    let core = tokens[at].core;
    let day = core.split(['T', 't']).next().unwrap_or(core);
    let parts: Vec<&str> = day.split(['-', '/', '.']).collect();
    if !parts.iter().all(|part| number(part)) || !dated(day, &parts) {
        return None;
    }
    Some((weekday_before(tokens, at), at, DATE))
}

// Whether three numbers read as a date: a year of four digits at one end, two
// digits each, or slashes between them. `1.2.3` is a version and
// `09-555-1234` a phone number. With its digits masked, `{n}.{n}.{n}` may be
// either and holds no value of the run, so it stays.
fn dated(day: &str, parts: &[&str]) -> bool {
    let &[first, middle, last] = parts else { return false };
    if parts.contains(&"{n}") {
        return !day.contains('.');
    }
    let short = |part: &str| part.len() <= 2;
    short(middle)
        && match (first.len(), last.len()) {
            (4, _) => short(last),
            (_, 4) => short(first),
            (2, 2) if middle.len() == 2 => true,
            _ => day.contains('/') && short(first) && short(last),
        }
}

// A time of day, `10:15`, `{n}:{n}:{n}`, `10:15pm`, or `10:15 pm`.
fn clock(tokens: &[Token<'_>], at: usize) -> Option<(usize, usize, &'static str)> {
    let lower = tokens[at].lower();
    let bare = ["am", "pm", "a.m", "p.m"]
        .iter()
        .find_map(|suffix| lower.strip_suffix(suffix))
        .unwrap_or(&lower);
    let parts: Vec<&str> = bare.split(':').collect();
    let minutes = |part: &&str| *part == "{n}" || part.len() == 2;
    if !(2..=3).contains(&parts.len())
        || !parts.iter().all(|part| number(part))
        || !parts[1..].iter().all(minutes)
    {
        return None;
    }
    let meridiem = tokens
        .get(at + 1)
        .is_some_and(|next| matches!(next.lower().as_str(), "am" | "pm" | "a.m" | "p.m"));
    Some((at, if meridiem { at + 1 } else { at }, TIME))
}

// A month's name beside a number, `23 December 2026`, `Dec {n}, {n}`, with
// any weekday before it.
fn named(tokens: &[Token<'_>], at: usize) -> Option<(usize, usize, &'static str)> {
    if !tokens[at].month() {
        return None;
    }
    let number_at = |index: usize| tokens.get(index).is_some_and(Token::number);
    let before = at.checked_sub(1).is_some_and(number_at);
    let after = number_at(at + 1);
    if !before && !after {
        return None;
    }
    let mut start = if before { at - 1 } else { at };
    start = weekday_before(tokens, start);
    let mut end = if after { at + 1 } else { at };
    if number_at(end + 1) {
        end += 1;
    }
    Some((start, end, DATE))
}

// A time relative to now: `{n} minutes ago`, `an hour ago`.
fn relative(tokens: &[Token<'_>], at: usize) -> Option<(usize, usize, &'static str)> {
    let lower = tokens[at].lower();
    let count = tokens[at].number() || matches!(lower.as_str(), "a" | "an");
    let unit = tokens.get(at + 1).is_some_and(|next| {
        let unit = next.lower();
        UNITS.contains(&unit.as_str()) || matches!(unit.as_str(), "year" | "years")
    });
    let ago = tokens.get(at + 2).is_some_and(|next| next.lower() == "ago");
    (count && unit && ago).then_some((at, at + 2, TIME))
}

fn weekday_before(tokens: &[Token<'_>], at: usize) -> usize {
    match at.checked_sub(1) {
        Some(before) if tokens[before].weekday() => before,
        _ => at,
    }
}

#[cfg(test)]
mod tests {
    use super::scrub;

    #[test]
    fn dates_and_times() {
        for (text, masked) in [
            ("Card added on Wednesday, 23 December 2026", "Card added on {date}"),
            ("Last saved Dec {n}, {n} at {n}:{n}", "Last saved {date} at {time}"),
            ("Due 2027-01-15", "Due {date}"),
            ("Wed, 23 Dec 2026", "{date}"),
            ("Opened {n}/{n}/{n}", "Opened {date}"),
            ("Opened 3/12/26", "Opened {date}"),
            ("Opened 23.12.2026", "Opened {date}"),
            ("Opened 23.12.26", "Opened {date}"),
            ("Synced 10:15 pm.", "Synced {time}."),
            ("Updated {n} minutes ago", "Updated {time}"),
            ("Edited an hour ago", "Edited {time}"),
            ("December {n}", "{date}"),
        ] {
            assert_eq!(scrub(text).as_deref(), Some(masked), "{text}");
        }
    }

    #[test]
    fn words_alone() {
        for text in [
            "You may add a card",
            "Page {n} of {n}",
            "Due",
            "Every Monday",
            "{n} cards",
            "Version 1.2.3",
            "Version {n}.{n}.{n}",
            "Release 10.4.2",
            "Ratio 16:9",
            "Call 09-555-1234",
        ] {
            assert_eq!(scrub(text), None, "{text}");
        }
    }
}
