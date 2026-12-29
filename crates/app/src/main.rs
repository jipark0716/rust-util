use lib::util::shutdown::Shutdown;
use clickhouse::Client;
use lib::batch::BatchConfig;
use lib::subscriber::ClickhouseLayer;
use tracing_subscriber::prelude::*;

#[tokio::main]
async fn main() {
    let client = Client::default()
        .with_url("http://localhost:8123")
        .with_user(env!("CLICKHOUSE_USER").to_string())
        .with_password(env!("CLICKHOUSE_PASSWORD").to_string())
        .with_database("service_log");
    let (layer, handle) = ClickhouseLayer::new(&client, BatchConfig::default());

    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer())
        .with(layer.with_filter(tracing_subscriber::filter::LevelFilter::INFO))
        .init();

    tracing::info!(trace_id = "afsd", "Hello, world!");

    // todo error report
    let _ = handle.shutdown().await;
}
