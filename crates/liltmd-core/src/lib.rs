pub mod document;
pub mod edit;
pub mod error;
pub mod files;
pub mod highlight;
pub mod inline;
pub mod markdown;
pub mod search;
pub mod stats;
pub mod text;
pub mod transaction;

pub use document::{DiskStamp, Document};
pub use edit::BlockPrefix;
pub use error::{CoreError, Result};
pub use files::{ExternalStatus, RecoverySnapshot, RecoveryStore};
pub use markdown::{
    parse_markdown, Alignment, Block, BlockKind, CodeBlock, FrontMatter, Heading, ListBlock,
    ListItem, ParsedDoc, TableBlock, TableCell, TableRow,
};
pub use search::SearchQuery;
pub use stats::DocStats;
pub use transaction::{HistoryEntry, TextEdit, Transaction};

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
