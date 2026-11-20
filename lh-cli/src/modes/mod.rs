//! The permission-mode surface: the Shift+Tab cycle, the auto-mode study
//! offer and pass. Pure state and decisions; the app dispatch executes them.

mod cycle;
mod offer;
pub mod strings;
mod study;

pub use cycle::next;
pub use offer::{StudyChoice, StudyOffer, render};
pub use study::{StudyPhase, prompt, study_required};