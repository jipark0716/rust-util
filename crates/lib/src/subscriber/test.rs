use crate::util::shutdown::Shutdown;
use super::{CREATE_TABLE, ClickhouseLayer, TracingLog};
use crate::batch::BatchConfig;
use clickhouse::Client;
use clickhouse::test::{Mock, handlers};
use tracing_subscriber::prelude::*;

fn messages(rows: &[TracingLog]) -> Vec<&str> {
    rows.iter().map(|row| row.message.as_str()).collect()
}

#[tokio::test]
async fn stores_event_with_span_context_on_shutdown() {
    let mock = Mock::new();
    let recorded = mock.add(handlers::record::<TracingLog>());
    let client = Client::default().with_mock(&mock);
    let (layer, handle) = ClickhouseLayer::new(&client, BatchConfig::default());
    let _guard = tracing::subscriber::set_default(tracing_subscriber::registry().with(layer));

    let outer = tracing::info_span!("outer", id = 1, late = tracing::field::Empty);
    outer.record("late", "recorded");
    outer.in_scope(|| {
        tracing::info_span!("inner", id = 2, kind = "span").in_scope(|| {
            tracing::warn!(kind = "event", ok = true, "hello {}", "world");
        });
    });
    tracing::info!("no span");

    handle.shutdown().await.unwrap();
    tracing::info!("ignored after shutdown");

    let rows: Vec<TracingLog> = recorded.collect().await;
    assert_eq!(messages(&rows), ["hello world", "no span"]);

    let row = &rows[0];
    assert!(row.timestamp > 0);
    assert_eq!(row.level, "WARN");
    assert_eq!(row.target, module_path!());
    assert_eq!(row.span, "outer:inner");
    let fields: Vec<_> = row
        .fields
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    assert_eq!(
        fields,
        [("id", "2"), ("kind", "event"), ("late", "recorded"), ("ok", "true")]
    );

    assert_eq!(rows[1].span, "");
    assert!(rows[1].fields.is_empty());
}

/// 유일한 워커가 버퍼를 기다려도 양보하므로 배치 worker가 버퍼를 비울 수 있어야 한다.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn waits_for_buffer_without_deadlock() {
    const EVENTS: usize = 20;

    let mock = Mock::new();
    let recorded: Vec<_> = (0..EVENTS)
        .map(|_| mock.add(handlers::record::<TracingLog>()))
        .collect();
    let client = Client::default().with_mock(&mock);
    let config = BatchConfig {
        buffer_size: 1,
        batch_size: 1,
        ..BatchConfig::default()
    };
    let (layer, handle) = ClickhouseLayer::new(&client, config);

    tokio::spawn(async move {
        let _guard = tracing::subscriber::set_default(tracing_subscriber::registry().with(layer));
        for i in 0..EVENTS {
            tracing::info!("{i}");
        }
    })
    .await
    .unwrap();
    handle.shutdown().await.unwrap();

    for (i, recorded) in recorded.into_iter().enumerate() {
        let rows: Vec<TracingLog> = recorded.collect().await;
        assert_eq!(messages(&rows), [i.to_string()]);
    }
}

/// 실제 서버의 스키마 검증까지 확인한다.
/// `CLICKHOUSE_URL=http://localhost:8123 cargo test -- --ignored`
#[tokio::test]
#[ignore = "requires a ClickHouse server"]
async fn stores_to_real_server() {
    let url = std::env::var("CLICKHOUSE_URL").expect("CLICKHOUSE_URL");
    let admin = Client::default().with_url(url);
    let database = format!("tracing_test_{}", std::process::id());
    admin.query(&format!("CREATE DATABASE {database}")).execute().await.unwrap();
    let client = admin.clone().with_database(&database);
    client.query(CREATE_TABLE).execute().await.unwrap();

    let (layer, handle) = ClickhouseLayer::new(&client, BatchConfig::default());
    let guard = tracing::subscriber::set_default(tracing_subscriber::registry().with(layer));
    tracing::info!(trace_id = "abc", "hello");
    handle.shutdown().await.unwrap();
    drop(guard);

    let rows = client
        .query("SELECT level, message, trace_id, abs(now() - timestamp) < 60 FROM tracing_log")
        .fetch_all::<(String, String, String, bool)>()
        .await
        .unwrap();
    admin.query(&format!("DROP DATABASE {database}")).execute().await.unwrap();

    assert_eq!(rows, [("INFO".into(), "hello".into(), "abc".into(), true)]);
}
