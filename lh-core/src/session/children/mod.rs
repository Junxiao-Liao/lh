mod child_events;
mod child_runner;
mod completion;
mod registry;

pub(crate) use child_runner::{ChildAssembly, ChildDatabaseOpeners};
pub(crate) use registry::ChildRegistry;

pub(crate) const CHILD_ID_PREFIX: &str = "c-";
