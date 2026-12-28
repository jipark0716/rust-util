use crate::batch;
use crate::clickhouse::entity::{ClickhouseExt, RetryCondition};
use crate::clickhouse::Entity;
use clickhouse::error::Error;
use clickhouse::Client;
use std::time::Duration;
use tokio_retry::strategy::{jitter, ExponentialBackoff};
use tokio_retry::RetryIf;

pub struct Flusher {
    client: Client,
}

pub trait FlusherFactory {
    fn create_flusher(&self) -> Flusher;
}

impl FlusherFactory for Client {
    fn create_flusher(&self) -> Flusher {
        Flusher {
            client: self.clone(),
        }
    }
}

#[async_trait::async_trait]
impl<T: Entity> batch::Flusher<T> for Flusher {
    #[tracing::instrument(level = "error", name = "clickhouse.flush", skip_all, fields(table = T::table()))]
    async fn flush(&self, batch: Vec<T>) {
        let strategy = ExponentialBackoff::from_millis(2)
            .factor(100)
            .max_delay(Duration::from_secs(5))
            .map(jitter)
            .take(5);

        let result = RetryIf::start(strategy, || self.client.save(&batch), RetryCondition {}).await;

        match result {
            Ok(()) => tracing::info!("Flushed batch of {} rows", batch.len()),
            Err(error) => tracing::error!(
                rows = batch.len(),
                %error,
                "failed to flush batch, dropping rows"
            ),
        }
    }
}
