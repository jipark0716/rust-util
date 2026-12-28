use std::collections::BTreeMap;
use std::fmt::Debug;
use tracing::field::{Field, Visit};

/// 필드 값을 문자열로 모은다. span의 extension에도 그대로 저장한다.
#[derive(Default)]
pub(super) struct Fields(pub(super) BTreeMap<String, String>);

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().to_string(), value.to_string());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.0.insert(field.name().to_string(), format!("{value:?}"));
    }
}
