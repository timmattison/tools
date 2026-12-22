//! Write a plugin of the NLE editor in Rust.
//!
//! A filter plugin has one of three forms. Implement the trait of the form for
//! a type, and give that type to the macro of the form:
//!
//! | Form | `type` in `plugin.json` | Trait | Macro |
//! | --- | --- | --- | --- |
//! | It changes the events of its region | `filter` | [`Filter`] | [`export_filter!`] |
//! | It changes what the events say, and nothing moves | `in-place-filter` | [`InPlaceFilter`] | [`export_in_place_filter!`] |
//! | It changes the length of its region | `span-filter` | [`SpanFilter`] | [`export_span_filter!`] |
//!
//! ```
//! use nle_plugin_guest::{Event, EventKind, Filter, OptionEntry};
//!
//! /// Removes what the user typed.
//! struct HideInput;
//!
//! impl Filter for HideInput {
//!     fn apply(events: Vec<Event>, _options: Vec<OptionEntry>) -> Result<Vec<Event>, String> {
//!         Ok(events
//!             .into_iter()
//!             .filter(|event| event.kind != EventKind::Input)
//!             .collect())
//!     }
//! }
//!
//! nle_plugin_guest::export_filter!(HideInput);
//! # fn main() {}
//! ```
//!
//! The author guide, `src/nle-plugins/PLUGINS.md` of the repository, tells how
//! to build, test, and install a plugin. The types come from the WIT package
//! `nle:plugin` in `src/nle-plugins/wit`.

/// The code that `wit-bindgen` generates for each world. The export macros use
/// it. A plugin uses the names at the root of this crate.
#[doc(hidden)]
pub mod bindings {
    pub mod filter {
        wit_bindgen::generate!({
            path: "../nle-plugins/wit",
            world: "filter-plugin",
            pub_export_macro: true,
            export_macro_name: "export",
            default_bindings_module: "nle_plugin_guest::bindings::filter",
            additional_derives: [PartialEq],
        });
    }

    pub mod in_place_filter {
        wit_bindgen::generate!({
            path: "../nle-plugins/wit",
            world: "in-place-filter-plugin",
            pub_export_macro: true,
            export_macro_name: "export",
            default_bindings_module: "nle_plugin_guest::bindings::in_place_filter",
            additional_derives: [PartialEq],
            with: {
                "nle:plugin/types@0.1.0": crate::bindings::filter::nle::plugin::types,
                "nle:plugin/log@0.1.0": crate::bindings::filter::nle::plugin::log,
            },
        });
    }

    pub mod span_filter {
        wit_bindgen::generate!({
            path: "../nle-plugins/wit",
            world: "span-filter-plugin",
            pub_export_macro: true,
            export_macro_name: "export",
            default_bindings_module: "nle_plugin_guest::bindings::span_filter",
            additional_derives: [PartialEq],
            with: {
                "nle:plugin/types@0.1.0": crate::bindings::filter::nle::plugin::types,
                "nle:plugin/log@0.1.0": crate::bindings::filter::nle::plugin::log,
            },
        });
    }
}

pub use bindings::filter::exports::nle::plugin::filter::Guest as Filter;
pub use bindings::filter::nle::plugin::log;
pub use bindings::filter::nle::plugin::types::{
    Event, EventKind, Knot, Mark, OptionEntry, OptionValue,
};
pub use bindings::in_place_filter::exports::nle::plugin::in_place_filter::{
    Guest as InPlaceFilter, RegionView,
};
pub use bindings::span_filter::exports::nle::plugin::span_filter::{
    Guest as SpanFilter, Span, SpanContext, TerminalSize,
};

/// Exports `$plugin` from the component. On each other target it exports
/// nothing, because the linkers of the operating systems refuse the names of
/// the exports of a component. It still makes sure of the trait there.
#[doc(hidden)]
#[macro_export]
macro_rules! __export {
    ($plugin:ident, $form:ident, $filter:ident) => {
        #[cfg(target_arch = "wasm32")]
        $crate::bindings::$form::export!($plugin);
        #[cfg(not(target_arch = "wasm32"))]
        const _: () = {
            let _ = <$plugin as $crate::$filter>::apply;
        };
    };
}

/// Makes the type, which implements [`Filter`], the filter of this plugin.
#[macro_export]
macro_rules! export_filter {
    ($plugin:ident) => {
        $crate::__export!($plugin, filter, Filter);
    };
}

/// Makes the type, which implements [`InPlaceFilter`], the filter of this
/// plugin.
#[macro_export]
macro_rules! export_in_place_filter {
    ($plugin:ident) => {
        $crate::__export!($plugin, in_place_filter, InPlaceFilter);
    };
}

/// Makes the type, which implements [`SpanFilter`], the filter of this plugin.
#[macro_export]
macro_rules! export_span_filter {
    ($plugin:ident) => {
        $crate::__export!($plugin, span_filter, SpanFilter);
    };
}
