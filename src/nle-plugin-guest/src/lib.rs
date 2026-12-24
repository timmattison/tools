//! Write a plugin of the NLE editor in Rust.
//!
//! A filter plugin has one of three forms. Implement the trait of the form for
//! a type, and give that type to the macro of the form:
//!
//! | Form | `type` in `plugin.json` | Trait | Macro |
//! | --- | --- | --- | --- |
//! | It moves the events of its region, and keeps their number | `filter` | [`Filter`] | [`export_filter!`] |
//! | It changes, adds, or removes events, and nothing moves | `in-place-filter` | [`InPlaceFilter`] | [`export_in_place_filter!`] |
//! | It changes the length of its region | `span-filter` | [`SpanFilter`] | [`export_span_filter!`] |
//!
//! An analyzer plugin reads the events of the edited recording, and it changes
//! nothing. Its `type` is `analyzer`, its trait is [`Analyzer`], and its macro is
//! [`export_analyzer!`].
//!
//! A renderer plugin draws on each frame of an exported video. Its `type` is
//! `renderer`, its trait is [`Renderer`], and its macro is [`export_renderer!`].
//! It draws with the functions of [`Frame`], which clip to the frame.
//!
//! ```
//! use nle_plugin_guest::{Event, EventKind, InPlaceFilter, OptionEntry, RegionView};
//!
//! /// Removes what the user typed.
//! struct HideInput;
//!
//! impl InPlaceFilter for HideInput {
//!     fn apply(
//!         events: Vec<Event>,
//!         _region: RegionView,
//!         _options: Vec<OptionEntry>,
//!     ) -> Result<Vec<Event>, String> {
//!         Ok(events
//!             .into_iter()
//!             .filter(|event| event.kind != EventKind::Input)
//!             .collect())
//!     }
//! }
//!
//! nle_plugin_guest::export_in_place_filter!(HideInput);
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
            additional_derives: [PartialEq],
        });
    }

    pub mod in_place_filter {
        wit_bindgen::generate!({
            path: "../nle-plugins/wit",
            world: "in-place-filter-plugin",
            pub_export_macro: true,
            export_macro_name: "export",
            additional_derives: [PartialEq],
            with: {
                "nle:plugin/types@0.1.2": crate::bindings::filter::nle::plugin::types,
                "nle:plugin/log@0.1.2": crate::bindings::filter::nle::plugin::log,
            },
        });
    }

    pub mod span_filter {
        wit_bindgen::generate!({
            path: "../nle-plugins/wit",
            world: "span-filter-plugin",
            pub_export_macro: true,
            export_macro_name: "export",
            additional_derives: [PartialEq],
            with: {
                "nle:plugin/types@0.1.2": crate::bindings::filter::nle::plugin::types,
                "nle:plugin/log@0.1.2": crate::bindings::filter::nle::plugin::log,
            },
        });
    }

    pub mod analyzer {
        wit_bindgen::generate!({
            path: "../nle-plugins/wit",
            world: "analyzer-plugin",
            pub_export_macro: true,
            export_macro_name: "export",
            additional_derives: [PartialEq],
            with: {
                "nle:plugin/types@0.1.2": crate::bindings::filter::nle::plugin::types,
                "nle:plugin/log@0.1.2": crate::bindings::filter::nle::plugin::log,
            },
        });
    }

    pub mod renderer {
        wit_bindgen::generate!({
            path: "../nle-plugins/wit",
            world: "renderer-plugin",
            pub_export_macro: true,
            export_macro_name: "export",
            additional_derives: [PartialEq],
            with: {
                "nle:plugin/types@0.1.2": crate::bindings::filter::nle::plugin::types,
                "nle:plugin/log@0.1.2": crate::bindings::filter::nle::plugin::log,
            },
        });
    }
}

pub use bindings::analyzer::exports::nle::plugin::analyzer::{Analysis, Guest as Analyzer, Metric};
pub use bindings::filter::exports::nle::plugin::filter::Guest as Filter;
pub use bindings::filter::nle::plugin::log;
pub use bindings::filter::nle::plugin::types::{
    Event, EventKind, Knot, Mark, OptionEntry, OptionValue,
};
pub use bindings::in_place_filter::exports::nle::plugin::in_place_filter::{
    Guest as InPlaceFilter, RegionView,
};
pub use bindings::renderer::exports::nle::plugin::renderer::{
    Cell, CellStyle, Grid, Guest as Renderer, RenderContext, Rgb, TerminalState,
};
pub use bindings::renderer::nle::plugin::canvas::{Frame, Rect, Rgba, TextStyle};
pub use bindings::span_filter::exports::nle::plugin::span_filter::{
    Guest as SpanFilter, Span, SpanContext, TerminalSize,
};

/// Exports `$plugin` from the component as the world of the module `$world`. Its
/// trait is `$plugin_trait` with the function `$function`. On each other target
/// it exports nothing, because the linkers of the operating systems refuse the names of
/// the exports of a component. It still makes sure of the trait there.
#[doc(hidden)]
#[macro_export]
macro_rules! __export {
    ($plugin:ident, $world:ident, $plugin_trait:ident, $function:ident) => {
        #[cfg(target_arch = "wasm32")]
        $crate::bindings::$world::export!($plugin with_types_in $crate::bindings::$world);
        #[cfg(not(target_arch = "wasm32"))]
        const _: () = {
            let _ = <$plugin as $crate::$plugin_trait>::$function;
        };
    };
}

/// Makes the type, which implements [`Filter`], the filter of this plugin.
#[macro_export]
macro_rules! export_filter {
    ($plugin:ident) => {
        $crate::__export!($plugin, filter, Filter, apply);
    };
}

/// Makes the type, which implements [`InPlaceFilter`], the filter of this
/// plugin.
#[macro_export]
macro_rules! export_in_place_filter {
    ($plugin:ident) => {
        $crate::__export!($plugin, in_place_filter, InPlaceFilter, apply);
    };
}

/// Makes the type, which implements [`SpanFilter`], the filter of this plugin.
#[macro_export]
macro_rules! export_span_filter {
    ($plugin:ident) => {
        $crate::__export!($plugin, span_filter, SpanFilter, apply);
    };
}

/// Makes the type, which implements [`Analyzer`], the analyzer of this plugin.
#[macro_export]
macro_rules! export_analyzer {
    ($plugin:ident) => {
        $crate::__export!($plugin, analyzer, Analyzer, analyze);
    };
}

/// Makes the type, which implements [`Renderer`], the renderer of this plugin.
#[macro_export]
macro_rules! export_renderer {
    ($plugin:ident) => {
        $crate::__export!($plugin, renderer, Renderer, render);
    };
}
