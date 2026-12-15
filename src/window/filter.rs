//! What the activity search understands: words, and `field:value` pairs such as `type:device`
//! or `relay:"Sim Rig"`.

use super::activity::Event;

pub const KINDS: [&str; 4] = ["device", "relay", "stream", "error"];
/// Values of `since:`, what they are called and how many seconds they are.
pub const PERIODS: [(&str, &str, u64); 4] = [("15m", "Last 15 minutes", 900), ("1h", "Last hour", 3600), ("24h", "Last 24 hours", 86_400), ("7d", "Last 7 days", 604_800)];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Field {
    Type,
    Relay,
    Device,
    Port,
    Source,
    Model,
    Since,
}

pub const FIELDS: [(Field, &str, &str); 7] = [
    (Field::Type, "type", "Event type"),
    (Field::Relay, "relay", "Relay name"),
    (Field::Device, "device", "Device name"),
    (Field::Port, "port", "Port ID"),
    (Field::Source, "source", "Streaming app"),
    (Field::Model, "model", "USB ID"),
    (Field::Since, "since", "Time range"),
];

impl Field {
    pub fn name(self) -> &'static str {
        FIELDS.iter().find(|f| f.0 == self).map_or("", |f| f.1)
    }

    pub fn title(self) -> &'static str {
        FIELDS.iter().find(|f| f.0 == self).map_or("", |f| f.2)
    }
}

/// One word or pair, where it stands in the query, and whether it can match anything.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub start: usize,
    pub end: usize,
    pub field: Option<Field>,
    pub value: String,
    pub valid: bool,
}

pub fn tokens(query: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = query.char_indices().peekable();
    while let Some(&(start, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let (mut field, mut value, mut quoted, mut end, mut text) = (None, String::new(), false, start, start);
        while let Some(&(at, c)) = chars.peek() {
            if c.is_whitespace() && !quoted {
                break;
            }
            chars.next();
            end = at + c.len_utf8();
            match c {
                '"' => quoted = !quoted,
                '\\' if quoted => {
                    if let Some((at, c)) = chars.next() {
                        value.push(c);
                        end = at + c.len_utf8();
                    }
                }
                ':' if field.is_none() && text == start && !quoted => {
                    field = FIELDS.iter().find(|f| f.1.eq_ignore_ascii_case(&value)).map(|f| f.0);
                    // Only the first colon can end a field's name.
                    text = end;
                    if field.is_some() { value.clear() } else { value.push(c) }
                }
                c => value.push(c),
            }
        }
        let lower = value.to_lowercase();
        let valid = !value.is_empty()
            && !quoted
            && match field {
                Some(Field::Type) => KINDS.contains(&lower.as_str()),
                Some(Field::Since) => PERIODS.iter().any(|p| p.0 == lower),
                _ => true,
            };
        out.push(Token { start, end, field, value, valid });
    }
    out
}

pub fn pair(field: Field, value: &str) -> String {
    let plain = !value.contains(|c: char| c.is_whitespace() || c == '"' || c == '\\');
    if plain { format!("{}:{value}", field.name()) } else { format!("{}:\"{}\"", field.name(), value.replace('\\', "\\\\").replace('"', "\\\"")) }
}

/// The query with `field` set to `value`, or without it.
pub fn with(query: &str, field: Field, value: Option<&str>) -> String {
    let rest = tokens(query).into_iter().filter(|t| t.field != Some(field)).map(|t| query[t.start..t.end].to_string());
    rest.chain(value.map(|v| pair(field, v))).collect::<Vec<_>>().join(" ")
}

pub fn value(query: &str, field: Field) -> Option<String> {
    tokens(query).into_iter().find(|t| t.field == Some(field) && t.valid).map(|t| t.value.to_lowercase())
}

pub fn matches(tokens: &[Token], e: &Event, now: u64) -> bool {
    let has = |s: Option<&str>, v: &str| s.is_some_and(|s| s.to_lowercase().contains(v));
    tokens.iter().all(|t| {
        let v = t.value.to_lowercase();
        match t.field {
            // Still being typed.
            Some(_) if v.is_empty() => true,
            Some(Field::Type) => !t.valid || e.kind == v,
            Some(Field::Since) => PERIODS.iter().find(|p| p.0 == v).is_none_or(|p| now.saturating_sub(e.at) <= p.2),
            Some(Field::Relay) => has(e.relay.as_deref(), &v),
            Some(Field::Device) => has(e.device.as_deref(), &v),
            Some(Field::Port) => e.port().is_some_and(|p| p.to_lowercase() == v),
            Some(Field::Source) => e.sources.iter().any(|s| has(Some(s), &v)),
            Some(Field::Model) => has(e.model.as_deref(), &v),
            None => e.words().contains(&v),
        }
    })
}

/// What could stand where the caret is: the range it replaces, the field it is for, and choices.
pub struct Suggestions {
    pub range: std::ops::Range<usize>,
    pub field: Option<Field>,
    pub options: Vec<String>,
}

pub fn suggest(query: &str, caret: usize, events: &[Event]) -> Suggestions {
    let here = tokens(query).into_iter().find(|t| t.start <= caret && caret <= t.end);
    let field = here.as_ref().and_then(|t| t.field);
    let typed = here.as_ref().map(|t| t.value.to_lowercase()).unwrap_or_default();
    let mut all: Vec<String> = match field {
        None => FIELDS.iter().map(|f| f.1.to_string()).collect(),
        Some(Field::Type) => KINDS.map(String::from).to_vec(),
        Some(Field::Since) => PERIODS.iter().map(|p| p.0.to_string()).collect(),
        Some(f) => events
            .iter()
            .flat_map(|e| match f {
                Field::Relay => e.relay.iter().cloned().collect(),
                Field::Device => e.device.iter().cloned().collect(),
                Field::Port => e.port().map(String::from).into_iter().collect(),
                Field::Model => e.model.iter().cloned().collect(),
                _ => e.sources.clone(),
            })
            .collect(),
    };
    let mut seen = std::collections::HashSet::new();
    all.retain(|v| seen.insert(v.clone()) && v.to_lowercase().contains(&typed) && (field.is_none() || v.to_lowercase() != typed));
    all.truncate(8);
    Suggestions { range: here.map_or(caret..caret, |t| t.start..t.end), field, options: all }
}

/// The query and caret after choosing `option`.
pub fn complete(query: &str, s: &Suggestions, option: &str) -> (String, usize) {
    let put = match s.field {
        Some(f) => pair(f, option) + " ",
        None => format!("{option}:"),
    };
    let after = query[s.range.end..].trim_start();
    // A field waits for its value, so what follows stays apart from it.
    let apart = if s.field.is_none() && !after.is_empty() { " " } else { "" };
    (format!("{}{put}{apart}{after}", &query[..s.range.start]), s.range.start + put.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(at: u64, kind: &str, device: &str) -> Event {
        serde_json::from_value(serde_json::json!({"at":at,"kind":kind,"message":"Connected automatically","slot":["rig","1-2"],"device":device,"relay":"Sim Rig","model":"046d:c24f"})).unwrap()
    }

    #[test]
    fn pairs_quotes_and_words_are_told_apart() {
        let t = |q: &str| tokens(q).into_iter().map(|t| (t.field, t.value, t.valid)).collect::<Vec<_>>();
        assert_eq!(t(r#"g29 relay:"Sim Rig" Type:device"#), [(None, "g29".into(), true), (Some(Field::Relay), "Sim Rig".into(), true), (Some(Field::Type), "device".into(), true)]);
        assert_eq!(t("model:046d:c24f"), [(Some(Field::Model), "046d:c24f".into(), true)]);
        assert_eq!(t("046d:c24f"), [(None, "046d:c24f".into(), true)]);
        assert_eq!(t(r#"type:nope relay:"Sim"#), [(Some(Field::Type), "nope".into(), false), (Some(Field::Relay), "Sim".into(), false)]);
        for name in ["Sim Rig", r#"a "b" \c"#, "żółty pad"] {
            assert_eq!(tokens(&pair(Field::Device, name))[0].value, name);
        }
    }

    #[test]
    fn filters_narrow_together() {
        let all = [event(1000, "device", "Logitech G29"), event(990, "device", "T-LCM"), event(10, "relay", "Logitech G29")];
        let hits = |q: &str| all.each_ref().map(|e| matches(&tokens(q), e, 1000));
        assert_eq!(hits(""), [true; 3]);
        assert_eq!(hits("logitech 1-2"), [true, false, true]);
        assert_eq!(hits("logitech since:15m"), [true, false, false]);
        assert_eq!(hits(r#"device:t-lcm relay:"sim rig" port:1-2"#), [false, true, false]);
        assert_eq!(hits("type:relay"), [false, false, true]);
        assert_eq!(hits("device:"), [true; 3], "half-typed filters hide nothing");
        assert_eq!(hits("type:rel"), [true; 3]);
    }

    #[test]
    fn filters_are_set_replaced_and_taken_off() {
        let q = with("g29", Field::Relay, Some("Sim Rig"));
        assert_eq!(q, r#"g29 relay:"Sim Rig""#);
        assert_eq!(with(&q, Field::Relay, Some("den")), "g29 relay:den");
        assert_eq!(with(&q, Field::Relay, None), "g29");
    }

    #[test]
    fn suggestions_follow_the_caret() {
        let all = [event(1, "device", "Logitech G29"), event(2, "device", "Logitech G29")];
        let q = "de since:1h";
        let s = suggest(q, 2, &all);
        assert_eq!(s.options, ["device", "model"].iter().filter(|o| o.contains("de")).map(|o| o.to_string()).collect::<Vec<_>>());
        let (q, caret) = complete(q, &s, "device");
        assert_eq!((q.as_str(), caret), ("device: since:1h", 7));
        let s = suggest("device:log", 10, &all);
        assert_eq!((s.field, s.options.as_slice()), (Some(Field::Device), &["Logitech G29".to_string()][..]));
        assert_eq!(complete("device:log", &s, "Logitech G29"), ("device:\"Logitech G29\" ".into(), 22));
    }
}
