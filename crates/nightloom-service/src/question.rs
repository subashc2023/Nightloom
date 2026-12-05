//! The model's own question on the CLI engines (item 1176): Codex's
//! `request_user_input` and Antigravity's `ask_question`, in the shape of
//! Claude Code's `AskUserQuestion`, so all three engines show the same
//! question card and log the same row.
//!
//! The card's input is Claude Code's: `{"questions": [{"question", "header",
//! "options": [{"label", "description"}], "multiSelect"}]}`. His answer is
//! the card's `answers` map, question text → answer (several picks joined
//! with ", "; his own words as typed). See [`crate::Approver::ask_user`].
//!
//! Wire shapes, measured 2026-12-05 against the real CLIs (nightshift-code
//! `notes/runner-design/1176-report-2026-12-05.md`):
//! - Codex 0.173 `item/tool/requestUserInput`: `{itemId, questions: [{id,
//!   header, question, isOther, isSecret, options: [{label, description}] |
//!   null}]}`, answered `{answers: {<id>: {answers: [string]}}}`. Offered
//!   outside Plan mode only with the `default_mode_request_user_input`
//!   feature on.
//! - Antigravity 1.5.24 `ask_question` (a `tool_call` over ACP, never a
//!   request): `rawInput: {questions: [{question, options: [string],
//!   is_multi_select}]}`; the call goes `pending` and the prompt ends
//!   `end_turn`; the next prompt is taken as the answer.

use serde_json::{Map, Value, json};

/// The card's tool name — Claude Code's, so the window draws its card.
pub use crate::agent::ask::QUESTION_TOOL;

/// Antigravity's name for its question tool.
pub const GEMINI_TOOL: &str = "ask_question";

/// A question's text, as the card keys his answer by it.
fn question_text(q: &Value) -> String {
    q.get("question")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// One option, from a `{label, description}` object or a bare string.
fn option(o: &Value) -> Option<Value> {
    match o {
        Value::String(s) if !s.trim().is_empty() => Some(json!({ "label": s, "description": "" })),
        Value::Object(m) => {
            let label = m.get("label").and_then(Value::as_str)?;
            let description = m.get("description").and_then(Value::as_str).unwrap_or("");
            Some(json!({ "label": label, "description": description }))
        }
        _ => None,
    }
}

/// Codex's questions as the card's input, and each question's Codex id
/// beside its text (the answer goes back by id).
pub fn from_codex(params: &Value) -> (Value, Vec<(String, String)>) {
    let mut ids = Vec::new();
    let questions: Vec<Value> = params
        .get("questions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let text = question_text(q);
            let id = q
                .get("id")
                .and_then(Value::as_str)
                .map(String::from)
                .unwrap_or_else(|| format!("q{}", i + 1));
            ids.push((id, text.clone()));
            let options: Vec<Value> = q
                .get("options")
                .and_then(Value::as_array)
                .map(|o| o.iter().filter_map(option).collect())
                .unwrap_or_default();
            let mut card = json!({
                "question": text,
                "header": q.get("header").and_then(Value::as_str).unwrap_or(""),
                "options": options,
                "multiSelect": false,
            });
            if q.get("isSecret").and_then(Value::as_bool) == Some(true) {
                card["secret"] = json!(true);
            }
            card
        })
        .collect();
    (json!({ "questions": questions }), ids)
}

/// The key of the card's answers map that carries his message in place of
/// an answer (item 1178) — a key no question's text has. Set by the window's
/// gate when he sends a message while the card waits; read by [`replied`].
pub const REPLIED: &str = "\u{1}replied";

/// The answers map for his message in place of an answer (item 1178): `id`
/// is the window's id for the queued row, reported back in the turn's
/// `MessageDelivered` so the row leaves his queue.
pub fn reply_answers(id: Option<&str>, text: &str) -> Value {
    json!({ REPLIED: { "id": id, "text": text.trim() } })
}

/// His message in place of an answer, when that is what came back: the
/// row's id (if the window gave one) and his words.
pub fn replied(got: &Result<Value, String>) -> Option<(Option<String>, String)> {
    let r = got.as_ref().ok()?.get(REPLIED)?;
    let text = r.get("text").and_then(Value::as_str)?.trim().to_string();
    if text.is_empty() {
        return None;
    }
    let id = r
        .get("id")
        .and_then(Value::as_str)
        .filter(|i| !i.trim().is_empty())
        .map(String::from);
    Some((id, text))
}

/// The row's result and whether it is an error: answered in Claude Code's
/// wording; his message in place of an answer in the words Claude's engine
/// refuses with (item 522's [`reply_reason`](crate::agent::ask::reply_reason),
/// so all three engines read the same); unanswered with the reason.
pub fn row_result(got: &Result<Value, String>) -> (String, bool) {
    if let Some((_, text)) = replied(got) {
        return (crate::agent::ask::reply_reason(&text), true);
    }
    match got {
        Ok(answers) => (answered_line(answers), false),
        Err(why) => (unanswered_words(why), true),
    }
}

/// The turn's report that his message went in place of an answer (item
/// 1178), as Claude's engine reports it (item 522): after the call's
/// result, under the row's id. `None` when no message did, or it had no id.
pub fn delivered(got: &Result<Value, String>) -> Option<crate::TurnEvent> {
    let (id, text) = replied(got)?;
    Some(crate::TurnEvent::MessageDelivered {
        id: id?,
        text,
        after: format!("in place of an answer to {QUESTION_TOOL}"),
        images: Vec::new(),
        documents: Vec::new(),
    })
}

/// His answers (or why there are none) as Codex's
/// `ToolRequestUserInputResponse`. Unanswered, every question carries the
/// reason, so the model reads it rather than an empty form; his message in
/// place of an answer goes as every question's answer (item 1178).
pub fn to_codex(ids: &[(String, String)], got: &Result<Value, String>) -> Value {
    let reply = replied(got).map(|(_, t)| crate::agent::ask::reply_reason(&t));
    let mut answers = Map::new();
    for (id, text) in ids {
        let said = match got {
            _ if reply.is_some() => reply.clone().unwrap_or_default(),
            Ok(a) => match a.get(text).and_then(Value::as_str) {
                Some(s) => s.to_string(),
                None => continue,
            },
            Err(why) => unanswered_words(why),
        };
        answers.insert(id.clone(), json!({ "answers": [said] }));
    }
    json!({ "answers": answers })
}

/// Antigravity's `ask_question` input as the card's.
pub fn from_gemini(raw: &Value) -> Value {
    let questions: Vec<Value> = raw
        .get("questions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|q| {
            let options: Vec<Value> = q
                .get("options")
                .and_then(Value::as_array)
                .map(|o| o.iter().filter_map(option).collect())
                .unwrap_or_default();
            json!({
                "question": question_text(q),
                "header": q.get("header").and_then(Value::as_str).unwrap_or(""),
                "options": options,
                "multiSelect": q.get("is_multi_select").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect();
    json!({ "questions": questions })
}

/// What goes to Antigravity as the next prompt: one answer alone (what it
/// takes as the answer, measured), several as `question: answer` lines.
pub fn to_gemini(card: &Value, got: &Result<Value, String>) -> String {
    // His message in place of an answer (item 1178): the next prompt says
    // so, in his words — Antigravity takes it as the question's answer.
    if let Some((_, text)) = replied(got) {
        return crate::agent::ask::reply_reason(&text);
    }
    let answers = match got {
        Ok(a) => a,
        Err(why) => return unanswered_words(why),
    };
    let texts: Vec<String> = card
        .get("questions")
        .and_then(Value::as_array)
        .map(|q| q.iter().map(question_text).collect())
        .unwrap_or_default();
    let said = |t: &str| answers.get(t).and_then(Value::as_str).map(String::from);
    if let [only] = texts.as_slice()
        && let Some(a) = said(only)
    {
        return a;
    }
    let lines: Vec<String> = texts
        .iter()
        .filter_map(|t| said(t).map(|a| format!("{t}: {a}")))
        .collect();
    if lines.is_empty() {
        return unanswered_words("");
    }
    lines.join("\n")
}

/// The row's result once answered — Claude Code's own wording, so the
/// answered row reads the same on every engine.
pub fn answered_line(answers: &Value) -> String {
    let pairs: Vec<String> = answers
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(q, a)| format!("\"{q}\"=\"{}\"", a.as_str().unwrap_or_default()))
                .collect()
        })
        .unwrap_or_default();
    format!(
        "User has answered your questions: {}. You can now continue with the user's answers in mind.",
        pairs.join(", ")
    )
}

/// What the model reads when he did not answer.
pub fn unanswered_words(why: &str) -> String {
    let why = why.trim();
    if why.is_empty() {
        "The user did not answer this question. Decide yourself and say what you chose.".into()
    } else {
        format!("The user did not answer this question: {why}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_questions_become_the_card_and_the_answer_goes_back_by_id() {
        // Measured from Codex 0.173 on 2026-12-05.
        let params = json!({"itemId": "call_1", "questions": [{"id": "color_preference",
            "header": "Color", "question": "Which color do you prefer?", "isOther": true,
            "isSecret": false, "options": [{"label": "Red", "description": "Choose red."},
            {"label": "Blue", "description": "Choose blue."}]}, {"id": "why",
            "header": "Why", "question": "Why?", "isOther": true, "isSecret": false, "options": null}]});
        let (card, ids) = from_codex(&params);
        assert_eq!(
            card["questions"][0]["question"],
            "Which color do you prefer?"
        );
        assert_eq!(card["questions"][0]["options"][1]["label"], "Blue");
        assert_eq!(card["questions"][1]["options"], json!([]));
        let got = Ok(json!({"Which color do you prefer?": "Blue", "Why?": "calm"}));
        assert_eq!(
            to_codex(&ids, &got),
            json!({"answers": {"color_preference": {"answers": ["Blue"]}, "why": {"answers": ["calm"]}}})
        );
        let skipped = to_codex(&ids, &Err("skipped".into()));
        assert_eq!(
            skipped["answers"]["why"]["answers"][0],
            "The user did not answer this question: skipped"
        );
    }

    #[test]
    fn a_message_in_place_of_an_answer_reads_as_on_claude() {
        // Item 1178.
        let got = Ok(reply_answers(Some("row-1"), " use green "));
        assert_eq!(
            replied(&got),
            Some((Some("row-1".into()), "use green".into()))
        );
        let words = crate::agent::ask::reply_reason("use green");
        assert_eq!(row_result(&got), (words.clone(), true));
        let ids = vec![("a".to_string(), "A?".to_string())];
        assert_eq!(
            to_codex(&ids, &got),
            json!({"answers": {"a": {"answers": [words.clone()]}}})
        );
        let card = from_gemini(&json!({"questions": [{"question": "A?", "options": ["x"]}]}));
        assert_eq!(to_gemini(&card, &got), words);
        assert!(matches!(delivered(&got),
            Some(crate::TurnEvent::MessageDelivered { id, text, .. }) if id == "row-1" && text == "use green"));
        // No id: answered all the same, nothing reported.
        assert!(delivered(&Ok(reply_answers(None, "x"))).is_none());
        // An ordinary answer is not a reply.
        assert_eq!(replied(&Ok(json!({"A?": "x"}))), None);
        assert!(row_result(&Err("skipped".into())).1);
    }

    #[test]
    fn gemini_questions_become_the_card_and_one_answer_goes_alone() {
        // Measured from Antigravity 1.5.24 on 2026-12-05.
        let raw = json!({"questions": [{"is_multi_select": false, "options": ["Red", "Blue"],
            "question": "Which color do you prefer?"}]});
        let card = from_gemini(&raw);
        assert_eq!(
            card["questions"][0]["options"][0],
            json!({"label": "Red", "description": ""})
        );
        assert_eq!(card["questions"][0]["multiSelect"], false);
        let got = Ok(json!({"Which color do you prefer?": "Blue"}));
        assert_eq!(to_gemini(&card, &got), "Blue");
        assert_eq!(
            answered_line(got.as_ref().unwrap()),
            "User has answered your questions: \"Which color do you prefer?\"=\"Blue\". You can now continue with the user's answers in mind."
        );
        let two = from_gemini(&json!({"questions": [{"question": "A?", "options": ["x"]},
            {"question": "B?", "options": ["y"], "is_multi_select": true}]}));
        assert_eq!(two["questions"][1]["multiSelect"], true);
        assert_eq!(
            to_gemini(&two, &Ok(json!({"A?": "x", "B?": "y"}))),
            "A?: x\nB?: y"
        );
    }
}
