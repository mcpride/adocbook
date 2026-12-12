mod hbs_renderer;
mod helpers;
#[cfg(feature = "search")]
mod search;
mod static_files;

pub use self::hbs_renderer::{HtmlHandlebars, chapter_patterns};
#[cfg(test)]
pub(crate) use self::hbs_renderer::{NOT_FOUND_CONTENT, NOT_FOUND_TITLE};
