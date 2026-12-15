//! nightloom-core: canonical conversation model, provider trait, and
//! event-sourced sessions.
//!
//! Nothing in this crate knows about HTTP, any specific vendor API, or any UI.
//! Providers translate the canonical types down to their wire format; the UI
//! and CLI are projections of the session event log.

pub mod context;
pub mod message;
pub mod prompt;
pub mod provider;
pub mod session;
pub mod todo;
pub mod tool;

pub use context::{
    BlockKind, BlockSource, ContextTotals, Size, WireBlock, WireMessage, WireSegment, WireView,
    estimate_tokens,
};
pub use message::{
    ContentBlock, DocumentInput, ImageInput, Message, Role, SUBAGENT_OPEN, text_attachment,
    undeliverable_document,
};
pub use prompt::{Segment, SegmentKind, SystemPrompt};
pub use provider::{
    CacheTtl, ChatRequest, EventStream, Provider, ProviderError, StreamEvent, Thinking, ToolDef,
    Usage,
};
pub use session::{
    CacheKey, ChatKind, ChatMode, Checkpoint, CompactMark, EditedAttachments, ForkedFrom,
    HelperRun, LoadReport, NO_REPLY_PREFIX, Published, SIGNED_OUT_REASON, STOPPED_BEFORE_REPLY,
    Session, SessionCost, SessionEvent, SourcedBlock, SourcedMessage, TitleBy, elision_marker,
    is_unanswered_stand_in, orphan_marker,
};
pub use todo::{TodoItem, TodoStatus};
pub use tool::{Effect, Tool};
