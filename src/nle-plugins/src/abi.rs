//! The types of the WIT package `nle:plugin` on the side of the host.
//!
//! `wasmtime` generates them from the files in `wit/`. The worlds share one set
//! of the types of the interfaces `types` and `log`.

pub(crate) mod filter {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "filter-plugin",
        additional_derives: [PartialEq],
    });
}

pub(crate) mod in_place_filter {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "in-place-filter-plugin",
        additional_derives: [PartialEq],
        with: {
            "nle:plugin/types": super::filter::nle::plugin::types,
            "nle:plugin/log": super::filter::nle::plugin::log,
        },
    });
}

pub(crate) mod span_filter {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "span-filter-plugin",
        additional_derives: [PartialEq],
        with: {
            "nle:plugin/types": super::filter::nle::plugin::types,
            "nle:plugin/log": super::filter::nle::plugin::log,
        },
    });
}

pub(crate) mod analyzer {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "analyzer-plugin",
        additional_derives: [PartialEq],
        with: {
            "nle:plugin/types": super::filter::nle::plugin::types,
            "nle:plugin/log": super::filter::nle::plugin::log,
        },
    });
}

pub(crate) use filter::nle::plugin::{log, types};

pub use analyzer::exports::nle::plugin::analyzer::{Analysis, Metric};
pub use in_place_filter::exports::nle::plugin::in_place_filter::RegionView;
pub use span_filter::exports::nle::plugin::span_filter::{Span, SpanContext, TerminalSize};
pub use types::{Event, EventKind, Knot, Mark};

impl From<crate::OptionEntry> for types::OptionEntry {
    fn from(entry: crate::OptionEntry) -> Self {
        Self {
            key: entry.key.as_str().to_owned(),
            value: match entry.value {
                crate::OptionValue::Number(value) => types::OptionValue::Number(value),
                crate::OptionValue::Integer(value) => types::OptionValue::Integer(value),
                crate::OptionValue::Boolean(value) => types::OptionValue::Boolean(value),
                crate::OptionValue::Text(value) => types::OptionValue::Text(value),
                crate::OptionValue::Choice(value) => types::OptionValue::Choice(value),
            },
        }
    }
}
