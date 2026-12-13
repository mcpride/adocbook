//! Theme dependencies for Mermaid diagrams.
//!
//! [Pele](https://github.com/obsidianmd/pele) 1.13.0 renders the diagrams. Its
//! license is in `front-end/mermaid/PELE-LICENSE.txt`, and the bundle starts
//! with a notice of it.

pub(crate) static PELE_JS: &[u8] = include_bytes!("../../front-end/mermaid/pele.js");
pub(crate) static JS: &[u8] = include_bytes!("../../front-end/mermaid/mermaid.js");
pub(crate) static CSS: &[u8] = include_bytes!("../../front-end/mermaid/mermaid.css");
