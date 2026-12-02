//! The recall check (nightshift item 1027, from 1023's research): a
//! message of his that points at something said or decided before ("we
//! talked about…", "I told you…", "was that built?") brings the chat a
//! line telling it to search its history before it answers — never to
//! answer "not known" or ask him to repeat himself from its context alone.
//!
//! Why a told-to-search line and not only the engine note's standing
//! pointer: measured over his own transcripts (1023's E0, nightshift
//! `notes/runner-design/1023y-design-2026-11-27.md`), a chat holding a
//! pointer searched unasked after 8.2% of hand-offs; 1023x measured a
//! compacted chat told to grep its history recalling 26.5 of 30 against
//! 19.5 untold. So the line comes at the moment it is needed, on the brief
//! hook's `UserPromptSubmit` (561) that already runs on every message —
//! no new process, and no text at all on a message without a cue.
//!
//! The cue, measured on 6,829 turns of his since Nov 1 (item 1027's
//! report): it fires on ~1.3% of messages, and most hits point at an
//! earlier chat or an earlier part of this one. The line says "if it is
//! not in your context", so a hit whose subject is still in view costs
//! only the line (~90 tokens), not a search.
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;

use super::ask::HookReply;
use super::brief::PROMPT_EVENT;

/// The flag after the chat directory on the `UserPromptSubmit` entry of a
/// chat that cannot read his history (an incognito chat, backlog 405: no
/// `search_chats`, no `read_chat`, and `~/.claude` refused): the hook adds
/// no line there.
pub const NO_HISTORY_ARG: &str = "--no-history";

/// What the chat reads beside a message with a cue. Tool names in full,
/// as the engine note gives them (the CLI's ToolSearch resolves those).
pub const NOTE: &str = "Recall check: his message points at something said, asked or decided \
before. If it is not in your context, search before you answer: \
mcp__nightloom__search_chats with scope chain (this chat's earlier hand-offs) first, then this \
project, then mcp__nightloom__read_chat on the best hit (send a subagent for a long read). Do \
not answer that it is not known, or ask him to repeat it, until you have searched.";

/// His phrasings of "this was said or done before", from 60 of his
/// messages that followed a reply which had missed one (item 1027's
/// report). His spellings included ("alr", "abt", "u", "tlaked").
static CUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)
          \b(?:we|u|you)(?:'ve|\s+have|\s+had)?\s+(?:already\s+|alr\s+|just\s+|previously\s+|literally\s+)?(?:talked|tlaked|discussed|spoke|went\s+over|decided|agreed|figured\s+out)\b
        | \bi\s+(?:already\s+|alr\s+|literally\s+)?(?:told|asked)\s+(?:you|u)\b
        | \b(?:one\s+thing|the\s+(?:other\s+)?(?:shit|stuff|thing|things))\s+i\s+(?:asked|said|mentioned)\b
        | \bremember\s+(?:what|when|that|how|the|our)\b
        | \b(?:earlier|before|previously|a\s+while\s+ago|last\s+time)\s+(?:i|we|you|u)\s+(?:said|asked|mentioned|talked|discussed|told|decided)\b
        | \bin\s+(?:another|the\s+other|other|a\s+previous|the\s+previous|an\s+earlier|the\s+last|past)\s+(?:chat|session|convo|conversation|thread)s?\b
        | \bi\s+thought\s+(?:we|you|u)\s+(?:already\s+|alr\s+)?(?:fixed|did|built|added|talked|said|had)\b
        | \b(?:was|were|is)\s+(?:that|this|it|those)\s+(?:ever\s+|already\s+)?(?:built|done|added|implemented|shipped)\b
        | \bdid\s+(?:you|u)\s+(?:already\s+)?(?:forget|add|build|do|implement|fix)\s+(?:to\s+)?(?:the|that|what|it|those)\b
        | \beverything\s+(?:we|i)\s+(?:talked|discussed|asked|said)\b
        ",
    )
    .expect("recall cue")
});

/// Blocks Nightloom or the CLI put inside the message that are not his
/// words (a task notification, a prompt-layer update, a reminder); his
/// pasted text (`<pasted_content>`) stays.
static NOT_HIS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?s)<(task-notification|system-reminder|prompt-layer-update|tools-used-before-summary|nightloom-[a-z-]+|engine-note)\b[^>]*>.*?</(?:task-notification|system-reminder|prompt-layer-update|tools-used-before-summary|nightloom-[a-z-]+|engine-note)>",
    )
    .expect("not his")
});

/// Whether his message points at something said or done before.
pub fn cue(prompt: &str) -> bool {
    let his = NOT_HIS.replace_all(prompt, " ");
    let t = his.trim_start();
    if t.starts_with("<command-") || t.starts_with("<local-command") {
        return false;
    }
    CUE.is_match(&his)
}

#[derive(Deserialize)]
struct PromptInput {
    #[serde(default)]
    hook_event_name: String,
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    agent_id: Option<String>,
}

/// `reply` with [`NOTE`] after whatever it already carries (the usage
/// line), when `stdin_json` is a message of his with a cue and the chat
/// can read its history. Anything else passes untouched.
pub fn with_note(reply: HookReply, stdin_json: &str, history: bool) -> HookReply {
    if !history {
        return reply;
    }
    let Ok(input) = serde_json::from_str::<PromptInput>(stdin_json) else {
        return reply;
    };
    if input.hook_event_name != PROMPT_EVENT
        || input.agent_id.as_deref().is_some_and(|a| !a.is_empty())
        || !cue(&input.prompt)
    {
        return reply;
    }
    let text = match reply.additional_context() {
        Some(have) => format!("{have}\n{NOTE}"),
        None => NOTE.to_string(),
    };
    let mut out = reply.with_context(Some(text));
    if let Some(o) = &mut out.hook_specific_output {
        o.hook_event_name = PROMPT_EVENT.into();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// His own phrasings from the transcripts the cue was drawn from.
    #[test]
    fn his_pointers_at_earlier_talk_are_cues() {
        for m in [
            "i feel like we had already talked about this discrepenayc between the next prompt",
            "noticed that currently it doesnt say like what the price of cache is i thoguht we talked about that",
            "Okay complete the task 3.1. Remember what we've tlaked about in other chats abt the right way",
            "earlier i said being able to access the threads interface sh be easier. was that built?",
            "did u add the other shit i asked like mention of blog or wtv",
            "Okay, sounds good? Backlpg is done? Everything we talked abt built?",
            "But I thought u alr added the monthly thing",
            "Why is the send button there? We've talked about this a billion times.",
            "you just closed Nightloom when I literally told you to wait for me",
            "Did you already add to the backlog the idea of having different tabs?",
        ] {
            assert!(cue(m), "should be a cue: {m}");
        }
    }

    #[test]
    fn ordinary_messages_are_not_cues() {
        for m in [
            "hi",
            "Add a backlog item for the lag when I click a tab.",
            "I talked with a couple of people about timelines",
            "make the dots brighter and the grid wider",
            "<task-notification><summary>we talked about this</summary></task-notification>",
            "<system-reminder>remember what the user said</system-reminder> go ahead",
            "<command-name>/clear</command-name>",
        ] {
            assert!(!cue(m), "should not be a cue: {m}");
        }
    }

    #[test]
    fn his_pasted_text_still_counts() {
        assert!(cue(
            "<pasted_content id=\"9f31\">\nAlso, I think we talked about this a while ago\n</pasted_content>"
        ));
    }

    fn prompt(text: &str) -> String {
        serde_json::json!({
            "session_id": "s1",
            "hook_event_name": "UserPromptSubmit",
            "prompt": text,
        })
        .to_string()
    }

    #[test]
    fn a_cue_adds_the_note_after_the_usage_line() {
        let usage = HookReply::pass().with_context(Some("Usage: 5-hour 40%".into()));
        let r = with_note(usage, &prompt("i thought we talked about that"), true);
        let o = r.hook_specific_output.as_ref().unwrap();
        assert_eq!(o.hook_event_name, PROMPT_EVENT);
        assert_eq!(o.permission_decision, "");
        assert_eq!(
            o.additional_context.as_deref(),
            Some(format!("Usage: 5-hour 40%\n{NOTE}").as_str())
        );
    }

    #[test]
    fn a_cue_with_no_usage_line_still_gets_the_note_under_the_prompt_event() {
        let r = with_note(
            HookReply::pass(),
            &prompt("did u add the thing i asked"),
            true,
        );
        let o = r.hook_specific_output.as_ref().unwrap();
        assert_eq!(o.hook_event_name, PROMPT_EVENT);
        assert_eq!(o.additional_context.as_deref(), Some(NOTE));
    }

    #[test]
    fn no_cue_no_history_a_tool_call_or_a_helper_change_nothing() {
        let plain = || HookReply::pass().with_context(Some("Usage".into()));
        assert_eq!(with_note(plain(), &prompt("make it blue"), true), plain());
        assert_eq!(
            with_note(plain(), &prompt("we talked about this"), false),
            plain()
        );
        let call = r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","prompt":"we talked about this"}"#;
        assert_eq!(with_note(plain(), call, true), plain());
        let helper = r#"{"hook_event_name":"UserPromptSubmit","agent_id":"a1","prompt":"we talked about this"}"#;
        assert_eq!(with_note(plain(), helper, true), plain());
        assert_eq!(with_note(plain(), "not json", true), plain());
    }

    #[test]
    fn the_note_names_the_full_tool_names() {
        assert!(NOTE.contains("mcp__nightloom__search_chats"));
        assert!(NOTE.contains("mcp__nightloom__read_chat"));
        assert!(NOTE.contains("scope chain"));
    }
}
