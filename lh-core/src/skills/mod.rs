mod builtin;
mod discovery;
mod frontmatter;
mod strings;
mod types;

pub(crate) use discovery::{discover, load_skill};
pub use types::{SkillCatalog, SkillDiagnostic, SkillDocument, SkillSource, SkillSummary};
