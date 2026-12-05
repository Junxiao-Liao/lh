mod builtin;
mod discovery;
mod frontmatter;
mod types;

pub use discovery::{discover, load_skill};
pub use types::{SkillCatalog, SkillDiagnostic, SkillDocument, SkillSource, SkillSummary};
