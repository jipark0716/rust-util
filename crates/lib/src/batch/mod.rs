mod config;
mod service;
mod error;

pub use config::BatchConfig as BatchConfig;
pub use error::BatchError as BatchError;
pub use service::default as default;

#[cfg(test)]
mod test {
    use std::sync::{Arc, Mutex};
    use crate::batch::default;
    use crate::batch::service::Flusher;

    struct Collector {
        vec: Mutex<Vec<u32>>,
    }

    impl Default for Collector {
        fn default() -> Self {
            Self {
                vec: Mutex::new(Vec::new()),
            }
        }
    }

    #[async_trait::async_trait]
    impl Flusher<u32> for Arc<Collector> {
        async fn flush(&self, batch: Vec<u32>) {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            for item in batch {
                let mut vec = self.vec.lock().unwrap();
                vec.push(item);
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn produce_collect() {
        let collector = Arc::<Collector>::default();
        let (sender, handle) = default::<u32>(collector.clone());

        sender.produce(4).await.unwrap();
        sender.produce(6).await.unwrap();

        drop(sender);

        handle.await.unwrap();

        let mut vec = collector.vec.lock().unwrap();
        assert_eq!(vec.iter().count(), 2);
        assert_eq!(vec.pop(), Some(6));
        assert_eq!(vec.pop(), Some(4));
    }
}