mod config;
mod service;
mod error;

pub use config::BatchConfig as BatchConfig;
pub use error::BatchError as BatchError;
pub use service::default as default;
pub use service::Producer as Producer;
pub use service::Flusher as Flusher;

#[cfg(test)]
mod test;