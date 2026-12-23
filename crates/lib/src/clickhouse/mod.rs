use clickhouse::Client;
use crate::batch::Flusher;

pub struct DBFlusher {
    client: Client
}

// #[async_trait::async_trait]
// impl <T: Send> Flusher<T> for DBFlusher {
//     async fn flush(&self, batch: Vec<T>) {
//         let buffer = self.client.insert::<T>("").await;
//
//     }
// }