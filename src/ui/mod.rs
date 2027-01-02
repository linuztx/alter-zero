//! Pure rendering helpers.
//!
//! These functions never touch the terminal directly — they either compute
//! plain data ([`wrap_text`], [`live_height`], [`repin`], [`cursor_position`]),
//! build ratatui [`Line`]s ([`message_lines`]), or render into a [`Buffer`]
//! ([`render_live`]). That keeps them unit-testable with a plain `Buffer` or
//! ratatui's `TestBackend`, with no real terminal involved.
//!
//! One module per area — see `docs/architecture/module-layout.md` for the map. Every styling
//! and geometry constant lives in `theme`, and all width math goes through
//! `cols` in `wrap`.

use std::collections::VecDeque;
use std::ops::Range;
use std::path::Path;
use std::time::Duration;

use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Margin, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Widget};
use unicode_segmentation::UnicodeSegmentation;

use crate::app::{
    App, BackgroundShell, BackgroundView, BgKind, CommandEffect, DeviceLogin, DeviceStatus,
    HistoryItem, HistorySearch, KeyOnboarding, KeyStep, LiveTail, ModelLoad, ModelPicker,
    PathDisplay, ProviderList, QueuedTurn, ResumeControl, ResumeDensity, ResumeExcerpt,
    ResumeFilter, ResumeNotice, ResumePicker, ResumePreview, ResumePreviewState, ResumeSort,
    ResumeStatus, Role, SearchState, SigninKind, SlashCommand, ToastKind, TokenArrow, ToolCall,
    ToolStatus, TurnStatus, TurnSummary, command_query, matching_commands,
};
use crate::file_search::FileMatch;
use crate::highlight;
use crate::llm::ModelEntry;
use crate::markdown;
use crate::textarea::TextArea;

mod agent;
mod animation;
mod archive_view;
mod ask_view;
mod assistant;
mod background_view;
mod blink;
mod cached_lines;
mod classifier_view;
mod compaction_row;
mod config_review_view;
mod context_usage_view;
mod context_view;
mod conversation;
mod diff_view;
mod discord_view;
mod donate_view;
mod effort_view;
mod elicit_view;
mod export_view;
mod file_cell;
mod footer;
mod frame_memo;
mod goal_view;
mod header;
mod hook_cell;
mod hooks_view;
mod image;
mod inline;
mod inline_diff;
mod layout;
mod live;
mod login_view;
mod mascot_view;
mod mcp_view;
mod menu;
mod message;
mod meter;
mod model_view;
mod offline;
mod open_elsewhere_view;
mod palette;
mod permission_view;
mod plugins_view;
mod prompt_cell;
mod reasoning;
mod recap_cell;
mod resume_view;
mod scrollback;
mod secrets_view;
mod settings_view;
mod skills_view;
mod spinner;
mod spinner_view;
mod sponsor_view;
mod status;
mod stream_render;
mod strip_floor;
mod table;
mod tasks;
mod theme;
mod theme_view;
mod tips;
mod tool;
mod tool_group;
mod transcript;
mod usage_view;
mod view_flow;
mod warning_cell;
mod warnings_view;
mod worktree_view;
mod wrap;

pub use self::agent::{
    agent_group_lines, agent_hint_line, agent_list_lines, agent_list_rows, agent_notice_lines,
    agent_view_status, live_agent_group_lines,
};
pub use self::animation::animation_frame_in;
pub use self::archive_view::{archive_confirm_height, archive_view_lines, render_archive_confirm};
pub use self::ask_view::{ask_height, ask_lines, ask_unread_options, render_ask};
pub use self::background_view::{background_view_lines, render_background_view};
pub use self::blink::BulletBlink;
pub use self::classifier_view::{classifier_body, classifier_lines};
pub use self::config_review_view::{
    config_review_height, config_review_lines, render_config_review,
};
pub use self::context_usage_view::{
    context_usage_height, context_usage_lines, render_context_usage,
};
pub use self::context_view::{
    ContextCache, DebugBody, context_body, context_lines, render_context_view,
};
pub use self::conversation::{banner_tail, committed_history, conversation_lines, repaint_lines};
pub use self::diff_view::{diff_body_rows, render_diff_view};
pub use self::discord_view::{discord_page_height, discord_view_lines, render_discord_page};
pub use self::donate_view::{donate_picker_height, donate_view_lines, render_donate_picker};
pub use self::effort_view::{effort_picker_height, effort_view_lines, render_effort_picker};
pub use self::elicit_view::{elicit_height, elicit_lines, render_elicit};
pub use self::export_view::{
    export_picker_height, export_text, export_view_lines, render_export_picker,
};
pub use self::footer::{
    backtrack_hint_line, display_cwd, footer_lines, footer_model_line, footer_rows,
    footer_workspace_line, queued_lines, queued_rows, search_line, shell_mode_line, toast_line,
    toast_rows,
};
pub use self::frame_memo::frame;
pub use self::goal_view::goal_confirm_height;
pub use self::header::{
    banner_block_lines, banner_frame_lines, banner_shows_art, header_lines, notice_card_lines,
    startup_notice_lines, startup_paragraph_lines, telemetry_notice_lines, update_notice_lines,
};
pub use self::hook_cell::hook_report_lines;
pub use self::hooks_view::{hooks_menu_height, hooks_view_lines, render_hooks_menu};
pub use self::image::{image_block_lines, image_lines, item_image_paths, item_images};
pub use self::layout::{
    Repin, background_view_height, cursor_position, cursor_visible, fitted_preview_rows, hang_rows,
    key_onboarding_height, live_height, modal_needs_rebuild, model_picker_height,
    overlay_cursor_seat, permission_height, preview_budget, preview_rows, region_is_modal, repin,
    restore_cursor_row, stream_preview_max_rows, strip_has_status,
};
pub use self::live::{render_live, render_live_with_preview};
pub use self::login_view::render_key_onboarding;
pub use self::mascot_view::{mascot_picker_height, render_mascot_picker};
pub use self::mcp_view::{mcp_menu_height, mcp_view_lines, render_mcp_menu};
pub use self::menu::{
    band_rows, centered_window, command_menu_lines, file_menu_lines, file_menu_rows, menu_rows,
    menu_window, shortcuts_lines, shortcuts_rows, skill_menu_lines, skill_menu_rows,
};
pub use self::message::{compaction_lines, message_lines};
pub use self::model_view::render_model_picker;
pub use self::offline::{offline_lines, offline_rows};
pub use self::open_elsewhere_view::{
    open_elsewhere_height, open_elsewhere_lines, render_open_elsewhere,
};
pub use self::palette::{activate_theme, active_theme, with_theme};
pub use self::permission_view::{permission_lines, permission_remember_label, render_permission};
pub use self::plugins_view::{plugins_menu_height, plugins_view_lines, render_plugins_menu};
pub use self::prompt_cell::loaded_prompt_line;
pub use self::reasoning::reasoning_lines;
pub use self::recap_cell::recap_lines;
pub use self::resume_view::{
    render_resume_picker, resume_page, resume_preview_max_scroll, resume_preview_width,
};
pub use self::scrollback::{
    Rebuild, RenderedScrollback, ScrollbackJob, ScrollbackRefill, ScrollbackRows, repaint_screen,
};
pub use self::secrets_view::{render_secrets_picker, secrets_picker_height, secrets_view_lines};
pub use self::settings_view::{render_settings, settings_height};
pub use self::skills_view::{render_skills_menu, skills_menu_height};
pub use self::spinner_view::{render_spinner_picker, spinner_picker_height};
pub use self::sponsor_view::{render_sponsor_page, sponsor_page_height, sponsor_view_lines};
pub use self::status::{
    background_notice_lines, format_elapsed, format_timeout, format_token_count, status_line,
    status_line_with_verb, styled_status_line, summary_lines,
};
pub use self::stream_render::StreamRender;
pub use self::strip_floor::StripFloor;
pub use self::tasks::{checklist_lines, idle_task_lines, task_rows};
pub use self::theme::{
    COMPACTED_NOTICE, LIVE_MIN_HEIGHT, REVIEW_PLUGIN_SCOPE, STATUS_FRAME_INTERVAL,
};
pub use self::theme_view::{render_theme_picker, theme_picker_height};
pub use self::tips::{tip_lines, tip_rows};
pub use self::tool::{held_run_len, resolved_tools_commit_lines, tool_commit_lines, tool_lines};
pub use self::tool_group::tool_group_lines;
pub use self::transcript::{
    RenderedTranscriptItem, ReplyRows, SessionTranscript, SessionTranscriptJob,
    TRANSCRIPT_WARM_WINDOW, TranscriptCache, TranscriptEntry, TranscriptJob, TranscriptPage,
    agent_transcript, agent_transcript_lines, backtrack_scroll, backtrack_scroll_for,
    render_tool_view, tool_view_body_rows, tool_view_max_scroll, tool_view_max_scroll_for,
    transcript_lines, transcript_page, transcript_selection,
};
pub use self::usage_view::{render_usage_page, usage_page_height, usage_view_lines};
pub use self::view_flow::{ViewFlow, view_body_skip, view_flow, view_flow_signature};
pub use self::warning_cell::warning_lines;
pub use self::warnings_view::{render_warnings_page, warnings_page_height, warnings_view_lines};
pub use self::worktree_view::{render_worktree_page, worktree_page_height, worktree_view_lines};
pub use self::wrap::wrap_text;

#[cfg(test)]
mod tests;
