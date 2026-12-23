use tokio::task::JoinHandle;
use crate::batch::service;
use crate::batch::service::{Flusher, Producer};

pub struct BatchConfig {
    pub(super) buffer_size: usize,
    pub(super) max_flush_term: std::time::Duration,
    pub(super) batch_size: usize,
}

impl Default for BatchConfig {
    fn default() -> Self {
        Self {
            buffer_size: 1024 * 16,
            max_flush_term: std::time::Duration::from_secs(5),
            batch_size: 1024,
        }
    }
}
impl BatchConfig {
    pub fn create<T: Send + 'static>(self, flusher: impl Flusher<T>) -> (Producer<T>, JoinHandle<()>) {
        service::new::<T>(self, flusher)
    }
}
