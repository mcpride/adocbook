//! adocBook HTML renderer.
//!
//! This is a fork of `mdbook-html` that adds support for AsciiDoc chapters.

mod html;
mod html_handlebars;
mod locale;
pub mod theme;
pub(crate) mod utils;

pub use html::{AsciidocConfig, AttributeValue, IncludeScope};
pub use html_handlebars::HtmlHandlebars;
