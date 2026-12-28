use super::entity::TracingLog;
use super::visitor::Fields;
use crate::batch::{BatchConfig, Producer};
use crate::clickhouse::{Entity, FlusherFactory};
use crate::util::BlockExt;
use clickhouse::Client;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::task::{JoinError, JoinHandle};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Subscriber};
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::Layer;

const FLUSH_SPAN: &str = "clickhouse.flush";

type SharedProducer = Arc<RwLock<Option<Producer<TracingLog>>>>;

/// tracing 이벤트를 배치로 모아 ClickHouse의 `tracing_log` 테이블에 저장하는 layer.
///
/// 버퍼가 가득 차면 이벤트를 버리지 않고, 자리가 날 때까지
/// 이벤트를 남긴 쪽이 다른 태스크에 양보하며 기다린다.
/// 저장 실패는 함께 등록된 다른 layer(`fmt` 등)에만 기록된다.
///
/// ```no_run
/// use lib::batch::BatchConfig;
/// use lib::subscriber::ClickhouseLayer;
/// use tracing_subscriber::prelude::*;
///
/// # async fn run() {
/// let client = clickhouse::Client::default().with_url("http://localhost:8123");
/// let (layer, handle) = ClickhouseLayer::new(&client, BatchConfig::default());
///
/// tracing_subscriber::registry()
///     .with(tracing_subscriber::fmt::layer())
///     .with(layer.with_filter(tracing_subscriber::filter::LevelFilter::INFO))
///     .init();
///
/// // ... 애플리케이션 실행 ...
///
/// handle.shutdown().await.unwrap();
/// # }
/// ```
pub struct ClickhouseLayer {
    producer: SharedProducer,
}

/// 전역 subscriber는 drop되지 않으므로, 종료 전에 [`shutdown`](Self::shutdown)을
/// 호출해야 버퍼에 남은 로그가 저장된다.
#[must_use = "call `shutdown` before exit, or buffered logs are lost"]
pub struct ShutdownHandle {
    producer: SharedProducer,
    worker: JoinHandle<()>,
}

impl ShutdownHandle {
    /// 수집을 멈추고 남은 로그가 모두 flush될 때까지 기다린다.
    pub async fn shutdown(self) -> Result<(), JoinError> {
        // 마지막 sender가 사라져야 worker가 종료된다.
        self.producer
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .take();

        self.worker.await
    }
}

impl ClickhouseLayer {
    /// 배치 worker를 spawn하므로 tokio 런타임 안에서 호출해야 한다.
    ///
    /// 버퍼가 가득 찼을 때 worker에 양보할 수 있도록 multi-thread 런타임을 써야 한다.
    pub fn new(client: &Client, config: BatchConfig) -> (Self, ShutdownHandle) {
        let (producer, worker) = config.create(client.create_flusher());
        let producer = Arc::new(RwLock::new(Some(producer)));

        (
            Self {
                producer: producer.clone(),
            },
            ShutdownHandle { producer, worker },
        )
    }
}

impl<S> Layer<S> for ClickhouseLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };

        let mut fields = Fields::default();
        attrs.record(&mut fields);
        span.extensions_mut().insert(fields);
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };

        if let Some(fields) = span.extensions_mut().get_mut::<Fields>() {
            values.record(fields);
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        if is_export_event(event, &ctx) {
            return;
        }

        let log = to_log(event, &ctx);

        let producer = self.producer.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(producer) = producer.as_ref() {
            // todo 실패 문자열 로그
            let _ = producer.produce(log).block();
        }
    }
}

/// 로그 저장하다가 남긴 로그는 다시 수집하지 않음
fn is_export_event<S>(event: &Event<'_>, ctx: &Context<'_, S>) -> bool
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    ctx.event_scope(event).into_iter().flatten().any(|span| {
        span.name() == FLUSH_SPAN
            && span
                .extensions()
                .get::<Fields>()
                .and_then(|fields| fields.0.get("table"))
                .is_some_and(|table| table == TracingLog::table())
    })
}

fn to_log<S>(event: &Event<'_>, ctx: &Context<'_, S>) -> TracingLog
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    let mut event_fields = Fields::default();
    event.record(&mut event_fields);
    let message = event_fields.0.remove("message").unwrap_or_default();

    let mut names = Vec::new();
    let mut fields = Fields::default().0;
    for span in ctx
        .event_scope(event)
        .into_iter()
        .flat_map(|s| s.from_root())
    {
        names.push(span.name());
        if let Some(span_fields) = span.extensions().get::<Fields>() {
            fields.extend(span_fields.0.clone());
        }
    }
    fields.extend(event_fields.0);

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_micros() as i64);

    TracingLog {
        timestamp,
        level: event.metadata().level().to_string(),
        target: event.metadata().target().to_string(),
        span: names.join(":"),
        message,
        fields,
    }
}
