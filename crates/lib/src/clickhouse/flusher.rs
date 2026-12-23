use crate::batch;
use crate::clickhouse::Entity;
use clickhouse::Client;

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
    async fn flush(&self, batch: Vec<T>) {
        let mut insert = self.client.insert::<T>(T::table()).await.unwrap();

        let len = batch.len();
        
        for row in batch {
            insert.write(&row).await.unwrap();
        }
        
        tracing::info!("Flushed batch of {} rows", len);

        insert.end().await.unwrap();
    }
}
