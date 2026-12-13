//! [Lini](https://github.com/monfa-red/lini) diagrams.
//!
//! The colors of Lini's SVG depend on `color-scheme`, which `diagrams.css` sets
//! to that of mdBook's theme.

use std::panic::{AssertUnwindSafe, catch_unwind};

/// Renders a Lini diagram to SVG.
pub(super) fn render(source: &str) -> Result<String, String> {
    catch_unwind(AssertUnwindSafe(|| lini::compile_str(source)))
        .map_err(|_| "Lini crashed".to_owned())?
        .map_err(|err| err.to_string())
}
