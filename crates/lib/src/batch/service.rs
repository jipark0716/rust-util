use crate::batch::{BatchConfig, BatchError};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{timeout_at, Instant};

pub struct Producer<T> {
    sender: mpsc::Sender<T>,
}

impl<T> Clone for Producer<T> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
        }
    }
}

impl<T> Producer<T> {
    pub async fn produce(&self, row: T) -> Result<(), BatchError> {
        self.sender.send(row).await.map_err(|_| BatchError::Closed)
    }
}

#[async_trait::async_trait]
pub trait Flusher<T>: Send + Sync + 'static {
    async fn flush(&self, batch: Vec<T>);
}

pub async fn execute<T>(
    flusher: impl Flusher<T>,
    config: BatchConfig,
    mut receiver: mpsc::Receiver<T>,
) {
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

        flusher.flush(buf).await;
    }
}

#[tracing::instrument(name = "batch.new", skip_all, fields(type = std::any::type_name::<T>()))]
pub(super) fn new<T: Send + 'static>(
    config: BatchConfig,
    flusher: impl Flusher<T>,
) -> (Producer<T>, JoinHandle<()>) {
    tracing::info!("spawning batch service");

    let (sender, receiver) = mpsc::channel::<T>(config.buffer_size);

    let handle = tokio::spawn(async move { execute(flusher, config, receiver).await });

    (Producer { sender }, handle)
}

pub fn default<T: Send + 'static>(flusher: impl Flusher<T>) -> (Producer<T>, JoinHandle<()>) {
    BatchConfig::default().create(flusher)
}
