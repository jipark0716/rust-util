use tokio::sync::mpsc;
use tokio::time::{timeout_at, Instant};
use crate::batch::{BatchConfig, BatchError};

pub struct Producer<T> {
    sender: mpsc::Sender<T>,
}

impl <T> Clone for Producer<T> {
    fn clone(&self) -> Self {
        Self { sender: self.sender.clone() }
    }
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

impl <T> dyn Flusher<T> {
    pub async fn execute(&self, config: BatchConfig, mut receiver: mpsc::Receiver<T>) {
        loop {
            let mut buf = Vec::<T>::with_capacity(config.batch_size);
            if receiver.recv_many(&mut buf, config.batch_size).await == 0 {
                break;
            }

            let deadline = Instant::now() + config.max_flush_term;
            while buf.len() < config.batch_size {
                let remaining = config.batch_size - buf.len();
                match timeout_at(deadline, receiver.recv_many(&mut buf, remaining)).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
            }

            self.flush(buf).await;
        }
    }
}

pub(super) fn new<T>(config: BatchConfig, flusher: impl Flusher<T>) -> Producer<T> {
    let (sender, receiver) = mpsc::channel::<T>(config.buffer_size);

    tokio::spawn(async move { flusher.execute(config, receiver).await });

    Producer { sender }
}

pub fn default<T>(flusher: impl Flusher<T>) -> Producer<T> {
    BatchConfig::default().create(flusher)
}