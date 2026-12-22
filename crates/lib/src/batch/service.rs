use std::error::Error;
use crate::batch::{BatchConfig, BatchError};

pub struct Producer<T> {
    sender: tokio::sync::mpsc::Sender<T>,
}

impl <T> Producer<T> {
    pub async fn produce(&self, row: T) -> Result<(), BatchError> {
        self.sender.send(row).await.map_err(|_| BatchError::Closed)
    }
}

#[async_trait::async_trait]
pub trait Flusher<T> {
    async fn flush(&self, batch: Vec<T>);
}

pub(super) fn new<T>(config: BatchConfig, flusher: impl Flusher<T>) -> Producer<T> {
    let (sender, receiver) = tokio::sync::mpsc::channel::<T>(config.buffer_size);



    Producer { sender }
}

pub fn default<T>(flusher: impl Flusher<T>) -> Producer<T> {
    BatchConfig::default().create(flusher)
}