//! Model selection: the catalog loader and the filtered model picker.

mod catalog;
mod picker;

pub use catalog::load_models;
pub use picker::ModelPicker;