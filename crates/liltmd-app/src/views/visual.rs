//! Inline WYSIWYG editor: blocks render with real typography and become
//! editable in place on click. Every change is committed as a minimal
//! transaction against the authoritative Markdown source, so untouched
//! Markdown (including markers and frontmatter) is preserved exactly.

mod edit_state;
mod editor;
mod hooks;
mod menu;
mod slash;
mod view;

#[cfg(test)]
mod tests;

#[allow(unused_imports)]
pub use edit_state::{
    begin_empty_edit, BlockMenuState, CodeEdit, DragState, InlineEdit, SlashState, VisualViewState,
};
#[allow(unused_imports)]
pub use hooks::{
    cancel_edit, current_block, format_inline_selection, format_link_selection, start_demo_edit,
};
pub use view::show;
