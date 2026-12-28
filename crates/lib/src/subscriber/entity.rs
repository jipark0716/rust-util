use crate::clickhouse::Entity;
use clickhouse::Row;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const CREATE_TABLE: &str = "\
CREATE TABLE IF NOT EXISTS tracing_log
(
    timestamp DateTime64(6, 'UTC'),
    level LowCardinality(String),
    target LowCardinality(String),
    span LowCardinality(String),
    message LowCardinality(String),
    fields Map(LowCardinality(String), String),
    trace_id String MATERIALIZED fields['trace_id'],
    INDEX idx_trace_id trace_id TYPE bloom_filter(0.01) GRANULARITY 1
)
ENGINE = MergeTree
PARTITION BY toDate(timestamp)
ORDER BY timestamp";

#[derive(Debug, Clone, PartialEq, Row, Serialize, Deserialize)]
pub struct TracingLog {
    /// Unix epoch 기준 마이크로초
    pub timestamp: i64,
    pub level: String,
    pub target: String,
    /// 바깥쪽부터 `:`로 이은 span 이름. span 밖이면 빈 문자열
    pub span: String,
    pub message: String,
    pub fields: BTreeMap<String, String>,
}

impl Entity for TracingLog {
    fn table() -> &'static str {
        "tracing_log"
    }
}
