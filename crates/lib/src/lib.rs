#[cfg(feature = "batch")]
pub mod batch;

#[cfg(feature = "clickhouse")]
pub mod clickhouse;

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn init_tracing() {
    tracing_subscriber::fmt()
      .with_test_writer()
      .init();
}