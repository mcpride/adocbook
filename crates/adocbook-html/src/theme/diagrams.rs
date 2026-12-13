//! Theme dependencies for diagrams.
//!
//! [Pele](https://github.com/obsidianmd/pele) 1.13.0 renders Mermaid diagrams.
//! Its license is in `front-end/diagrams/PELE-LICENSE.txt`, and the bundle
//! starts with a notice of it.

pub(crate) static PELE_JS: &[u8] = include_bytes!("../../front-end/diagrams/pele.js");
pub(crate) static MERMAID_JS: &[u8] = include_bytes!("../../front-end/diagrams/mermaid.js");
pub(crate) static CSS: &[u8] = include_bytes!("../../front-end/diagrams/diagrams.css");
