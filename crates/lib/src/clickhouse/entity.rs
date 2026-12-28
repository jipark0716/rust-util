use clickhouse::error::Error;
use clickhouse::{Client, RowOwned, RowWrite};
use serde::Serialize;
use tokio::task::consume_budget;
use tokio_retry::Condition;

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
            consume_budget().await;
        }

        insert.end().await
    }
}

pub struct RetryCondition {}

impl Condition<Error> for RetryCondition {
    fn should_retry(&mut self, error: &Error) -> bool {
        let transient = is_transient(error);
        if transient {
            tracing::warn!(%error, "transient insert error");
        }
        transient
    }
}

/// 같은 요청을 다시 보내면 성공할 수 있는 에러인지 판단한다.
pub(super) fn is_transient(error: &Error) -> bool {
    match error {
        Error::Network(_) | Error::TimedOut => true,
        Error::BadResponse(message) => is_transient_response(message),
        _ => false,
    }
}

/// `BadResponse`는 `Code: 241. DB::Exception: ...` 형식이며,
/// 본문이 없는 응답은 `503 Service Unavailable` 형식이다.
fn is_transient_response(message: &str) -> bool {
    let (is_exception, rest) = match message.strip_prefix("Code: ") {
        Some(rest) => (true, rest),
        None => (false, message),
    };
    let digits = rest
        .split(|c: char| !c.is_ascii_digit())
        .next()
        .unwrap_or("");
    let Ok(code) = digits.parse::<u32>() else {
        return false;
    };

    if !is_exception {
        return matches!(code, 502..=504);
    }

    matches!(
        code,
        159 // TIMEOUT_EXCEEDED
        | 202 // TOO_MANY_SIMULTANEOUS_QUERIES
        | 203 // NO_FREE_CONNECTION
        | 209 // SOCKET_TIMEOUT
        | 210 // NETWORK_ERROR
        | 241 // MEMORY_LIMIT_EXCEEDED
        | 242 // TABLE_IS_READ_ONLY
        | 252 // TOO_MANY_PARTS
        | 285 // TOO_FEW_LIVE_REPLICAS
        | 319 // UNKNOWN_STATUS_OF_INSERT
        | 999 // KEEPER_EXCEPTION
    )
}
