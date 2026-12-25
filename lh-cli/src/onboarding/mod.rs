mod catalog;
mod hub_render;
mod step_render;
mod steps;
pub mod strings;

pub use catalog::{
    OnboardingStatus, edit_modes, flat_ordered_extensions, ordered_extension_groups,
    permission_modes,
};
pub(crate) use catalog::{onboarding_description_lines, row_lines_for_step};
pub use hub_render::{OnboardingDrawSpec, draw_onboarding_screen};
pub use steps::{
    OnboardingFlow, OnboardingStep, QuitChoice, SetupFocus, StepStatus, needs_initial_setup,
};
