//! Login and logout: the provider/credential flow, credential I/O and rendering.

mod flow;
mod render;
pub mod strings;
mod store;

pub use flow::{LoginFlow, LoginOutcome, LoginStage, ProviderChoice};
pub use render::render;
pub use store::{
    begin_subscription, complete_subscription, present, remove, saved_tokens, store_api_key,
};