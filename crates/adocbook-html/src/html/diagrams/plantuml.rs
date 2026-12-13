//! PlantUML diagrams, rendered by [`plantuml_core`], a port of PlantUML to Rust.

use super::Includes;
use plantuml_core::tim::resolver::{BundledResolver, ResolvedFile, Resolver};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::rc::Rc;

/// Renders a PlantUML diagram to SVG.
///
/// Like in Asciidoctor Diagram, `@startuml` and `@enduml` can be left out.
pub(super) fn render(source: &str, includes: &Includes) -> Result<String, String> {
    let has_start = source
        .lines()
        .any(|line| line.trim_start().starts_with("@start"));
    let source = if has_start {
        source.to_owned()
    } else {
        format!("@startuml\n{source}\n@enduml\n")
    };
    let resolver = Rc::new(FileResolver {
        includes: includes.clone(),
    });
    // A bug in the young library mustn't stop the whole book.
    catch_unwind(AssertUnwindSafe(|| {
        plantuml_core::render_with(&source, resolver)
    }))
    .map_err(|_| "PlantUML crashed".to_owned())?
    .map_err(|err| err.to_string())
}

/// Reads the files of `!include`, with the same restrictions as `include::` in
/// AsciiDoc, and the standard library and themes that come with PlantUML.
struct FileResolver {
    includes: Includes,
}

impl Resolver for FileResolver {
    fn read_file(&self, name: &str, current_dir: Option<&str>) -> Option<ResolvedFile> {
        let path = self.includes.resolve(current_dir.map(Path::new), name)?;
        let content = std::fs::read_to_string(&path).ok()?;
        let content = content
            .strip_prefix('\u{feff}')
            .unwrap_or(&content)
            .to_owned();
        Some(ResolvedFile {
            content,
            dir: path.parent().map(|dir| dir.to_string_lossy().into_owned()),
            identity: path.to_string_lossy().into_owned(),
        })
    }

    fn file_exists(&self, path: &str) -> bool {
        self.includes.resolve(None, path).is_some()
    }

    fn read_stdlib(&self, name: &str) -> Option<String> {
        BundledResolver.read_stdlib(name)
    }

    fn all_stdlib_names(&self) -> Vec<String> {
        BundledResolver.all_stdlib_names()
    }

    fn read_theme(
        &self,
        name: &str,
        from: Option<&str>,
        current_dir: Option<&str>,
    ) -> Option<String> {
        BundledResolver.read_theme(name, from, current_dir)
    }

    fn all_theme_names(&self) -> Vec<String> {
        BundledResolver.all_theme_names()
    }
}
