use crate::batch;
use crate::clickhouse::entity::ClickhouseExt;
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
    async fn flush(&self, batch: Vec<T>) {
        let strategy = ExponentialBackoff::from_millis(2)
            .factor(100)
            .max_delay(Duration::from_secs(5))
            .map(jitter)
            .take(5);

        let result = RetryIf::start(
            strategy,
            || self.client.save(&batch),
            |error: &Error| {
                let transient = is_transient(error);
                if transient {
                    tracing::warn!(table = T::table(), %error, "transient insert error");
                }
                transient
            },
        )
        .await;

        match result {
            Ok(()) => tracing::info!("Flushed batch of {} rows", batch.len()),
            Err(error) => tracing::error!(
                table = T::table(),
                rows = batch.len(),
                %error,
                "failed to flush batch, dropping rows"
            ),
        }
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
