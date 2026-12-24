use super::flusher::is_transient;
use super::{Entity, FlusherFactory};
use crate::batch::Flusher;
use clickhouse::error::Error;
use clickhouse::test::{Mock, handlers};
use clickhouse::{Client, Row};
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Row, Serialize, Deserialize)]
struct Event {
    id: u32,
}

impl Entity for Event {
    fn table() -> &'static str {
        "event"
    }
}

// Mock은 처리되지 않은 핸들러가 남거나 핸들러 없는 요청이 오면 drop 시점에 패닉하므로,
// 등록한 핸들러 수가 곧 기대하는 요청 수다.

#[tokio::test]
async fn retries_transient_error_with_whole_batch() {
    let mock = Mock::new();
    let flusher = Client::default().with_mock(&mock).create_flusher();

    mock.add(handlers::exception(241));
    mock.add(handlers::exception(202));
    let recorded = mock.add(handlers::record::<Event>());

    flusher.flush(vec![Event { id: 1 }, Event { id: 2 }]).await;

    let rows: Vec<Event> = recorded.collect().await;
    assert_eq!(rows, vec![Event { id: 1 }, Event { id: 2 }]);
}

#[tokio::test]
async fn does_not_retry_permanent_error_and_keeps_working() {
    let mock = Mock::new();
    let flusher = Client::default().with_mock(&mock).create_flusher();

    mock.add(handlers::exception(60));
    flusher.flush(vec![Event { id: 1 }]).await;

    let recorded = mock.add(handlers::record::<Event>());
    flusher.flush(vec![Event { id: 2 }]).await;

    let rows: Vec<Event> = recorded.collect().await;
    assert_eq!(rows, vec![Event { id: 2 }]);
}

#[tokio::test(start_paused = true)]
async fn gives_up_after_max_retries() {
    let mock = Mock::new();
    let flusher = Client::default().with_mock(&mock).create_flusher();

    // 최초 1회 + 재시도 5회
    for _ in 0..6 {
        mock.add(handlers::exception(241));
    }

    flusher.flush(vec![Event { id: 1 }]).await;
}

#[test]
fn classifies_errors() {
    let bad = |message: &str| Error::BadResponse(message.to_string());

    assert!(is_transient(&Error::Network("connection reset".into())));
    assert!(is_transient(&Error::TimedOut));
    assert!(is_transient(&bad("Code: 252. DB::Exception: Too many parts")));
    assert!(is_transient(&bad("Code: 999")));
    assert!(is_transient(&bad("503 Service Unavailable")));

    assert!(!is_transient(&bad("Code: 60. DB::Exception: Table does not exist")));
    assert!(!is_transient(&bad("Code: 516. DB::Exception: Authentication failed")));
    assert!(!is_transient(&bad("Code: 2520")));
    assert!(!is_transient(&bad("404 Not Found")));
    assert!(!is_transient(&bad("unexpected")));
    assert!(!is_transient(&Error::SchemaMismatch("id".to_string())));
}
