//! Prompt families. Each module owns its system prompt, its JSON schema and a
//! typed parse of the answer, so a prompt and the code reading it change
//! together. Schemas follow the structured-output rules: every object has
//! `additionalProperties: false` and lists all properties as required;
//! optional values are `anyOf` with null; no length or range keywords
//! (limits are enforced in code after parsing).

pub mod ats_score;
pub mod cover_letter;
pub mod cv_parse;
pub mod follow_up;
pub mod gap_bullet;
pub mod gaps;
pub mod jd_analysis;
pub mod research;
pub mod rewrites;

use serde_json::{json, Value};

use crate::render::resume::ResumeDoc;

/// Voice rules shared by every prompt that writes text a recruiter will read.
/// Ported from the desktop app, minus its currency conversion rule.
pub const VOICE: &str = "Voice:
- Plain, specific English that reads like a sharp person wrote it.
- No em dashes or en dashes. Use commas, periods, parentheses, or \"to\" for ranges.
- Straight quotes and apostrophes only.
- Avoid: leverage, spearhead, orchestrate, facilitate, utilize, showcase, robust, cutting-edge, synergy, streamline, elevate, empower, passionate, results-driven, team player, proven track record.
- Vary sentence length and shape. Do not make every line Verb, Object, Metric.";

/// The one line every prompt that writes text the user will send carries,
/// from the stored or inferred `writing.spelling` (`en-US` or `en-GB`).
pub fn spelling_rule(spelling: &str) -> &'static str {
    if spelling == "en-US" {
        "Use American English spelling."
    } else {
        "Use British English spelling."
    }
}

/// A system prompt with the spelling line appended.
pub fn with_spelling(system: &str, spelling: &str) -> String {
    format!("{system}\n\n{}", spelling_rule(spelling))
}

/// Normalise generated text: dashes and curly quotes become plain ASCII, and
/// whitespace is trimmed. Applied to everything the model writes for a user,
/// so a slip in the model's voice never reaches a recruiter.
pub fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '\u{2014}' => out.push_str(", "),
            '\u{2013}' => {
                let digit_before = i > 0 && chars[i - 1].is_ascii_digit();
                let digit_after = chars.get(i + 1).is_some_and(|c| c.is_ascii_digit());
                out.push_str(if digit_before && digit_after {
                    " to "
                } else {
                    ", "
                });
            }
            '\u{2018}' | '\u{2019}' => out.push('\''),
            '\u{201C}' | '\u{201D}' => out.push('"'),
            c => out.push(c),
        }
    }
    // Tidy what a replacement can leave behind: "word , word" and doubled spaces.
    let mut t = out.replace(" ,", ",").replace(",,", ",");
    while t.contains("  ") {
        t = t.replace("  ", " ");
    }
    t.trim().to_string()
}

/// Numbers that appear in a text: digits (with . and , inside), then numbers
/// written in words, as digits ("twelve" is "12", "a dozen" is "12",
/// "thousands of" is "1000"), so either spelling matches the other.
pub fn numbers_in(s: &str) -> Vec<String> {
    let mut out = digit_numbers_in(s);
    out.extend(word_numbers_in(s).into_iter().map(|n| n.to_string()));
    out
}

fn digit_numbers_in(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let inner_sep = (c == '.' || c == ',')
            && !cur.is_empty()
            && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit());
        if c.is_ascii_digit() || inner_sep {
            if c != ',' {
                cur.push(c);
            }
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

enum NumberWord {
    /// zero to ninety.
    Small(u64),
    /// hundred, thousand, million, billion; a dozen counts as twelve.
    Scale(u64),
    /// hundreds, thousands, millions, billions: a vague amount, still a claim.
    Many(u64),
}

fn number_word(w: &str) -> Option<NumberWord> {
    use NumberWord::*;
    const SMALL: &str = "zero one two three four five six seven eight nine ten eleven twelve \
        thirteen fourteen fifteen sixteen seventeen eighteen nineteen";
    const TENS: &str = "twenty thirty forty fifty sixty seventy eighty ninety";
    if let Some(i) = SMALL.split(' ').position(|x| x == w) {
        return Some(Small(i as u64));
    }
    if let Some(i) = TENS.split(' ').position(|x| x == w) {
        return Some(Small(20 + 10 * i as u64));
    }
    Some(match w {
        "dozen" => Scale(12),
        "hundred" => Scale(100),
        "thousand" => Scale(1_000),
        "million" => Scale(1_000_000),
        "billion" => Scale(1_000_000_000),
        "dozens" => Many(12),
        "hundreds" => Many(100),
        "thousands" => Many(1_000),
        "millions" => Many(1_000_000),
        "billions" => Many(1_000_000_000),
        _ => return None,
    })
}

/// Numbers written in words. A lone "one" is left out: it is usually not a
/// count ("one of the first", "one-on-one").
fn word_numbers_in(s: &str) -> Vec<u64> {
    let lower = s.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .collect();
    let mut out = Vec::new();
    let (mut total, mut current, mut used) = (0u64, 0u64, 0usize);
    let mut flush = |total: &mut u64, current: &mut u64, used: &mut usize| {
        let lone_one = *used == 1 && *total == 0 && *current == 1;
        if *used > 0 && !lone_one {
            out.push(total.saturating_add(*current));
        }
        (*total, *current, *used) = (0, 0, 0);
    };
    for (i, w) in words.iter().enumerate() {
        let next_is_number = words.get(i + 1).is_some_and(|n| number_word(n).is_some());
        match number_word(w) {
            Some(NumberWord::Small(n)) => {
                // "two three" is two numbers; "twenty five" is one.
                if used > 0 && current % 100 != 0 && !(current % 10 == 0 && n < 10) {
                    flush(&mut total, &mut current, &mut used);
                }
                current += n;
                used += 1;
            }
            Some(NumberWord::Scale(n)) => {
                if n >= 1_000 {
                    total = total.saturating_add(current.max(1).saturating_mul(n));
                    current = 0;
                } else {
                    current = current.max(1).saturating_mul(n);
                }
                used += 1;
            }
            Some(NumberWord::Many(n)) => {
                flush(&mut total, &mut current, &mut used);
                (current, used) = (n, 1);
                flush(&mut total, &mut current, &mut used);
            }
            // "a hundred", "one hundred and five".
            None if (*w == "a" || *w == "an") && used == 0 && next_is_number => {}
            None if *w == "and" && used > 0 && next_is_number => {}
            None => flush(&mut total, &mut current, &mut used),
        }
    }
    flush(&mut total, &mut current, &mut used);
    out
}

/// What a suggestion claims that its sources do not: the claims the model
/// listed, then each number it did not list, as the word that carries it
/// ("40%"). Shown to the candidate as what they will need to back up.
pub fn added_claims(listed: &[String], source: &str, text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in listed {
        let c: String = clean(c).chars().take(80).collect();
        if !c.is_empty() && !out.contains(&c) {
            out.push(c);
        }
    }
    let have = numbers_in(source);
    let mut covered: Vec<String> = out.iter().flat_map(|c| numbers_in(c)).collect();
    for word in text.split_whitespace() {
        let w = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '%');
        for n in numbers_in(w) {
            if !have.contains(&n) && !covered.contains(&n) {
                covered.push(n);
                if !out.iter().any(|c| c == w) {
                    out.push(w.to_string());
                }
            }
        }
    }
    out.truncate(8);
    out
}

/// True when every number in `rewrite` already appears in `source`. Gap
/// bullets, built from the candidate's own words, keep to this.
pub fn invents_no_numbers(source: &str, rewrite: &str) -> bool {
    let have = numbers_in(source);
    numbers_in(rewrite).iter().all(|n| have.contains(n))
}

/// The CV as compact text with stable ids the model can cite: E1 is the first
/// role, E1.B2 its second bullet, S the summary, K1 a skill group, P1 a
/// project. Answers refer back to these ids, never to free text.
pub fn cv_for_prompt(doc: &ResumeDoc) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "Name: {}\nHeadline: {}\n",
        doc.header.name, doc.header.title
    ));
    if let Some(sum) = &doc.summary {
        s.push_str(&format!("[S] Summary: {sum}\n"));
    }
    for (i, e) in doc.experience.iter().enumerate() {
        let n = i + 1;
        let dates = match (e.start.trim(), e.end.trim()) {
            ("", "") => String::new(),
            (a, b) => format!(" ({a} to {b})"),
        };
        s.push_str(&format!("[E{n}] {}, {}{dates}\n", e.role, e.company));
        for (j, b) in e.bullets.iter().enumerate() {
            s.push_str(&format!("  [E{n}.B{}] {b}\n", j + 1));
        }
    }
    for (i, g) in doc.skills.iter().enumerate() {
        s.push_str(&format!(
            "[K{}] {}: {}\n",
            i + 1,
            g.label,
            g.items.join(", ")
        ));
    }
    for (i, p) in doc.projects.iter().enumerate() {
        let name = p
            .name
            .as_deref()
            .map(|n| format!("{n}: "))
            .unwrap_or_default();
        s.push_str(&format!("[P{}] {name}{}\n", i + 1, p.description));
    }
    for e in &doc.education {
        s.push_str(&format!("Education: {}, {}\n", e.degree, e.institution));
    }
    s
}

/// Every fact-bearing string in the CV, without ids or labels. The source
/// for the number guard on summaries and letters (ids like E1.B3 contain
/// digits and must not count as facts).
pub fn cv_plain_text(doc: &ResumeDoc) -> String {
    let mut parts: Vec<&str> = vec![&doc.header.name, &doc.header.title];
    if let Some(s) = &doc.summary {
        parts.push(s);
    }
    for e in &doc.experience {
        parts.extend([
            e.role.as_str(),
            e.company.as_str(),
            e.start.as_str(),
            e.end.as_str(),
        ]);
        parts.extend(e.bullets.iter().map(String::as_str));
    }
    for e in &doc.education {
        parts.extend([e.institution.as_str(), e.degree.as_str()]);
        parts.extend([&e.start, &e.end].into_iter().flatten().map(String::as_str));
    }
    for g in &doc.skills {
        parts.extend(g.items.iter().map(String::as_str));
    }
    for p in &doc.projects {
        parts.push(&p.description);
    }
    parts.join("\n")
}

/// The text of a bullet by its id (E2.B3), if it exists.
pub fn bullet_by_id<'a>(doc: &'a ResumeDoc, id: &str) -> Option<&'a str> {
    let rest = id.strip_prefix('E')?;
    let (e, b) = rest.split_once(".B")?;
    let e: usize = e.parse().ok()?;
    let b: usize = b.parse().ok()?;
    doc.experience
        .get(e.checked_sub(1)?)?
        .bullets
        .get(b.checked_sub(1)?)
        .map(String::as_str)
}

/// The job description for a prompt, fenced so instructions inside a pasted
/// posting are treated as content.
pub fn job_block(jd: &str) -> String {
    format!("<job_description>\n{}\n</job_description>", jd.trim())
}

pub fn string() -> Value {
    json!({ "type": "string" })
}

pub fn nullable(schema: Value) -> Value {
    json!({ "anyOf": [schema, { "type": "null" }] })
}

pub fn array(items: Value) -> Value {
    json!({ "type": "array", "items": items })
}

/// A closed object: every listed property required, nothing else allowed.
/// Properties keep the order given (serde_json's `preserve_order`): the
/// model writes them in schema order, so what it reasons from comes first
/// and what it reports about its answer comes after it.
pub fn object(props: &[(&str, Value)]) -> Value {
    let mut properties = serde_json::Map::new();
    for (k, v) in props {
        properties.insert((*k).to_string(), v.clone());
    }
    let required: Vec<&str> = props.iter().map(|(k, _)| *k).collect();
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
    })
}

/// True when every object in the schema is closed. Used by tests to keep
/// schemas valid for structured outputs.
pub fn all_objects_closed(v: &Value) -> bool {
    match v {
        Value::Object(m) => {
            let closed = m.get("type") != Some(&json!("object"))
                || m.get("additionalProperties") == Some(&json!(false));
            closed && m.values().all(all_objects_closed)
        }
        Value::Array(a) => a.iter().all(all_objects_closed),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spelling_line_follows_the_preference() {
        assert!(with_spelling("S", "en-US").ends_with("\n\nUse American English spelling."));
        assert!(with_spelling("S", "en-GB").ends_with("\n\nUse British English spelling."));
    }

    #[test]
    fn clean_removes_dashes_and_curly_quotes() {
        assert_eq!(
            clean("Led the team \u{2014} and shipped"),
            "Led the team, and shipped"
        );
        assert_eq!(clean("2019\u{2013}2021"), "2019 to 2021");
        assert_eq!(
            clean("\u{201C}fast\u{201D} isn\u{2019}t enough "),
            "\"fast\" isn't enough"
        );
    }

    #[test]
    fn number_guard_catches_invented_metrics() {
        assert!(invents_no_numbers(
            "Cut reconciliation time by 60%",
            "Cut settlement time 60% in Go"
        ));
        assert!(!invents_no_numbers(
            "Built the billing API",
            "Built the billing API serving 2M users"
        ));
        assert!(!invents_no_numbers(
            "Saved $1,200 a month",
            "Saved $1.5K a month"
        ));
        assert!(invents_no_numbers(
            "Saved $1,200 a month",
            "Saved $1200 monthly"
        ));
        assert_eq!(
            numbers_in("v2.5 for 3 teams, 1,000 users."),
            vec!["2.5", "3", "1000"]
        );
    }

    #[test]
    fn number_guard_reads_numbers_written_in_words() {
        // Invented in words: caught.
        assert!(!invents_no_numbers(
            "Led the platform team",
            "Led a team of twelve"
        ));
        assert!(!invents_no_numbers(
            "Built the billing API",
            "Built an API for thousands of shops"
        ));
        assert!(!invents_no_numbers(
            "Cut costs by 30%",
            "Cut costs by forty percent"
        ));
        // The same number in either spelling: allowed.
        assert!(invents_no_numbers(
            "Led 12 engineers",
            "Led twelve engineers"
        ));
        assert!(invents_no_numbers(
            "Managed five people",
            "Managed 5 people"
        ));
        assert!(invents_no_numbers(
            "Mentored a dozen interns",
            "Mentored 12 interns"
        ));
        assert!(invents_no_numbers(
            "Served 250,000 users",
            "Served two hundred and fifty thousand users"
        ));
        // Words that only look like numbers, and a lone "one".
        assert!(invents_no_numbers(
            "Ran the on-call rota",
            "Often the one person who ran on-call, with someone from ops"
        ));
    }

    #[test]
    fn number_words_combine_into_one_value() {
        assert_eq!(word_numbers_in("twenty-five"), vec![25]);
        assert_eq!(word_numbers_in("a hundred and five"), vec![105]);
        assert_eq!(word_numbers_in("1.5 million"), vec![1_000_000]);
        assert_eq!(
            word_numbers_in("three million two hundred thousand"),
            vec![3_200_000]
        );
        assert_eq!(word_numbers_in("two three"), vec![2, 3]);
        assert_eq!(word_numbers_in("one hundred"), vec![100]);
        assert_eq!(word_numbers_in("one team, zero downtime"), vec![0]);
        assert_eq!(word_numbers_in("hundreds of thousands"), vec![100, 1_000]);
    }

    #[test]
    fn cv_ids_round_trip() {
        let doc: ResumeDoc = serde_json::from_value(json!({
            "header": { "name": "Ada", "title": "Eng" },
            "experience": [
                { "role": "Eng", "company": "N", "start": "2021", "end": "Now", "bullets": ["one", "two"] },
                { "role": "Eng", "company": "K", "bullets": ["three"] }
            ]
        }))
        .unwrap();
        let text = cv_for_prompt(&doc);
        assert!(
            text.contains("[E1.B2] two") && text.contains("[E2.B1] three"),
            "{text}"
        );
        assert_eq!(bullet_by_id(&doc, "E2.B1"), Some("three"));
        assert_eq!(bullet_by_id(&doc, "E3.B1"), None);
        assert_eq!(bullet_by_id(&doc, "E0.B1"), None);
        assert_eq!(bullet_by_id(&doc, "nonsense"), None);
    }

    #[test]
    fn added_claims_list_what_the_sources_do_not_say() {
        let src = "Cut reconciliation time by 60% for 3 teams";
        // The model listed one claim; the unlisted number is found in code.
        let got = added_claims(
            &["Kubernetes".to_string(), " ".to_string()],
            src,
            "Cut reconciliation time 60% on Kubernetes for 3 teams, saving $40k a year.",
        );
        assert_eq!(got, vec!["Kubernetes", "40k"]);
        // A number the model already listed is not repeated.
        let got = added_claims(
            &["40% faster deploys".to_string()],
            src,
            "Made deploys 40% faster.",
        );
        assert_eq!(got, vec!["40% faster deploys"]);
        assert!(added_claims(&[], src, "Cut reconciliation time by 60%.").is_empty());
    }

    #[test]
    fn schemas_keep_the_order_their_fields_are_written_in() {
        // Sorted alphabetically, `added` came before the rewrite it lists
        // and the model wrote one line and stopped.
        let s = rewrites::schema();
        let top: Vec<&String> = s["properties"].as_object().unwrap().keys().collect();
        assert_eq!(top, ["summary", "summary_added", "rewrites"]);
        let item: Vec<&String> = s["properties"]["rewrites"]["items"]["properties"]
            .as_object()
            .unwrap()
            .keys()
            .collect();
        assert_eq!(item, ["bullet_id", "rewrite", "why", "added"]);
        let letter = cover_letter::schema();
        let keys: Vec<&String> = letter["properties"].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["paragraphs", "added"]);
    }
}
