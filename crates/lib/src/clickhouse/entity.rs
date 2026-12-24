use clickhouse::error::Error;
use clickhouse::{Client, RowOwned, RowWrite};
use serde::Serialize;

pub trait Entity: Serialize + Send + Sync + RowOwned + RowWrite {
    fn table() -> &'static str;
}

#[async_trait::async_trait]
pub trait ClickhouseExt {
    async fn save<T: Entity>(&self, batch: &[T]) -> Result<(), Error>;
}

#[async_trait::async_trait]
impl ClickhouseExt for Client {
    async fn save<T: Entity>(&self, batch: &[T]) -> Result<(), Error> {
        let mut insert = self.insert::<T>(T::table()).await?;

        for row in batch {
            insert.write(row).await?;
        }

        insert.end().await
    }
}
