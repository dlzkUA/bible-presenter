//! Spelling, grammar and punctuation check of a song's text, on request (a
//! button in the song editor), through the free LanguageTool service.
//!
//! Only the lyrics being checked are sent — no file names, paths or user data.
//! The control window shows the result; nothing is changed without a click.

use serde_json::{json, Value};
use std::time::Duration;

const ENDPOINT: &str = "https://api.languagetool.org/v2/check";
/// The free service takes at most 20 KB per request.
const MAX_TEXT: usize = 18 * 1024;

fn form_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `{ text, language? }` → `{ language, matches: [{ offset, length, message, replacements: [..] }] }`.
/// Offsets are in UTF-16 code units, as JavaScript strings count them.
pub fn check(arg: &Value) -> Result<Value, String> {
    let text = arg.get("text").and_then(|t| t.as_str()).unwrap_or("");
    if text.trim().is_empty() {
        return Ok(json!({ "language": "", "matches": [] }));
    }
    if text.len() > MAX_TEXT {
        return Err("SPELL_TOO_LONG".into());
    }
    let lang = arg.get("language").and_then(|l| l.as_str()).filter(|l| !l.is_empty()).unwrap_or("auto");
    let lang: String = lang.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(12).collect();
    let mut body = format!("text={}&language={}", form_encode(text), form_encode(&lang));
    if lang == "auto" {
        // Languages with several variants need one picked when guessing.
        body.push_str("&preferredVariants=en-US%2Cpt-BR%2Cde-DE%2Cnl-NL%2Cca-ES");
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("BiblePresenter")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .post(ENDPOINT)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .body(body)
        .send()
        .map_err(|_| "SPELL_OFFLINE".to_string())?;
    if resp.status().as_u16() == 429 {
        return Err("SPELL_BUSY".into());
    }
    if !resp.status().is_success() {
        return Err(format!("SPELL_FAILED: {}", resp.status()));
    }
    let v: Value = resp.json().map_err(|e| e.to_string())?;
    Ok(simplify(&v))
}

/// Only what the editor shows, so a change in the service's answer can't
/// reach the page in an unexpected shape.
fn simplify(v: &Value) -> Value {
    let language = v["language"]["detectedLanguage"]["name"].as_str().or(v["language"]["name"].as_str()).unwrap_or("");
    let matches: Vec<Value> = v["matches"]
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or(&[])
        .iter()
        .filter_map(|m| {
            let offset = m["offset"].as_u64()?;
            let length = m["length"].as_u64()?;
            let replacements: Vec<&str> = m["replacements"]
                .as_array()
                .map(|r| r.iter().filter_map(|x| x["value"].as_str()).take(5).collect())
                .unwrap_or_default();
            Some(json!({
                "offset": offset,
                "length": length,
                "message": m["message"].as_str().unwrap_or(""),
                "replacements": replacements,
                "kind": m["rule"]["issueType"].as_str().unwrap_or(""),
            }))
        })
        .take(300)
        .collect();
    json!({ "language": language, "matches": matches })
}

#[cfg(test)]
mod tests {
    #[test]
    fn answer_is_reduced_to_what_the_editor_needs() {
        let raw = serde_json::json!({
            "language": { "name": "Ukrainian", "detectedLanguage": { "name": "Ukrainian" } },
            "matches": [
                { "offset": 3, "length": 4, "message": "Можлива помилка", "rule": { "issueType": "misspelling" },
                  "replacements": [{ "value": "слава" }, { "value": "слова" }], "context": { "text": "x" } },
                { "message": "no offset" }
            ]
        });
        let v = super::simplify(&raw);
        assert_eq!(v["language"], "Ukrainian");
        assert_eq!(v["matches"].as_array().unwrap().len(), 1);
        assert_eq!(v["matches"][0]["replacements"][1], "слова");
        assert!(v["matches"][0].get("context").is_none());
        assert_eq!(super::form_encode("a b&ї"), "a+b%26%D1%97");
    }
}
