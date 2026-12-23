use clickhouse::{RowOwned, RowWrite};
use serde::Serialize;

pub trait Entity: Serialize + Send + Sync + RowOwned + RowWrite {
    fn table() -> &'static str;
}