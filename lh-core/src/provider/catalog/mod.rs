mod capabilities;
mod fetch;
mod orm;
mod reader;
mod shape_reader;
mod store;

pub use capabilities::infer_thinking;
pub use fetch::CatalogFetcher;
pub use reader::{CatalogRead, CatalogReader, ReaderRegistry};
pub(crate) use shape_reader::CORE_READER_NAME;
pub use store::CatalogStore;

pub(crate) use orm::register;
