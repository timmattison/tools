use std::sync::Mutex;

use super::*;
use crate::types::EventType;

fn event(time: f64, data: &str) -> Event {
    Event {
        time,
        event_type: EventType::Output,
        data: data.to_owned(),
    }
}

fn applied(kind: &str) -> AppliedAnalyzer {
    AppliedAnalyzer {
        kind: FilterKind::new(kind),
        options: FilterOptions::new(),
    }
}

fn marker(time: f64) -> Mark {
    Mark {
        time,
        label: "日本語 🎉".to_owned(),
    }
}

fn metric(value: f64) -> Metric {
    Metric {
        name: "Café".to_owned(),
        value,
        unit: Some("s".to_owned()),
    }
}

/// A registry whose analyzer `a` gives `analysis`.
fn giving(analysis: Analysis) -> AnalyzerRegistry {
    let mut registry = AnalyzerRegistry::new();
    registry.register(
        FilterKind::new("a"),
        Arc::new(move |_, _| Ok(analysis.clone())),
    );
    registry
}

/// The one outcome of the analyzer `a` of a registry that gives `analysis`.
fn outcome(analysis: Analysis) -> Result<Analysis, String> {
    let mut outcomes = giving(analysis).run(&[], &[applied("a")]);
    assert_eq!(outcomes.len(), 1, "one analyzer has one outcome");
    outcomes.remove(0)
}

#[test]
fn an_analyzer_gets_the_events_and_its_options_and_its_answer_comes_back() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&calls);
    let analysis = Analysis {
        marks: vec![marker(4.0), marker(0.0)],
        metrics: vec![metric(-2.5)],
    };
    let answer = analysis.clone();
    let mut registry = AnalyzerRegistry::new();
    registry.register(
        FilterKind::new("a"),
        Arc::new(move |events, options| {
            seen.lock()
                .unwrap()
                .push((events.to_vec(), options.clone()));
            Ok(answer.clone())
        }),
    );
    let events = [event(0.5, "日本語"), event(2.0, "🎉")];
    let options = FilterOptions::new().with("seconds", 2.5);
    let analyzer = AppliedAnalyzer {
        kind: FilterKind::new("a"),
        options: options.clone(),
    };

    assert_eq!(registry.run(&events, &[analyzer]), [Ok(analysis)]);
    assert_eq!(*calls.lock().unwrap(), [(events.to_vec(), options)]);
}

#[test]
fn an_analyzer_that_fails_does_not_stop_the_others() {
    let mut registry = giving(Analysis {
        metrics: vec![metric(1.0)],
        ..Analysis::default()
    });
    registry.register(
        FilterKind::new("broken"),
        Arc::new(|_, _| Err("it failed. Do this.".to_owned())),
    );
    let good = Ok(Analysis {
        metrics: vec![metric(1.0)],
        ..Analysis::default()
    });

    assert_eq!(
        registry.run(&[], &[applied("a"), applied("broken"), applied("a")]),
        [good.clone(), Err("it failed. Do this.".to_owned()), good]
    );
}

#[test]
fn an_analyzer_whose_plugin_is_not_loaded_gives_the_name_and_the_next_step() {
    let outcomes = AnalyzerRegistry::new().run(&[], &[applied("plugin:find-pauses")]);

    assert_eq!(
        outcomes,
        [Err(
            "no analyzer plugin `find-pauses` is loaded. Put its folder into the plugins \
             directory and start the editor again, or remove the analyzer."
                .to_owned()
        )]
    );
}

#[test]
fn an_analyzer_of_a_kind_with_no_prefix_gives_the_kind_and_the_next_step() {
    let mut registry = AnalyzerRegistry::new();
    registry.register(
        FilterKind::new("plugin:find-pauses"),
        Arc::new(|_: &[Event], _: &FilterOptions| Ok(Analysis::default())),
    );

    let outcomes = registry.run(&[], &[applied("find-pauses")]);

    assert_eq!(
        outcomes,
        [Err(
            "the kind `find-pauses` names no plugin, because it has no prefix `plugin:`. Remove \
             the analyzer. If its plugin is loaded, add it again."
                .to_owned()
        )]
    );
}

#[test]
fn an_answer_with_a_time_or_a_value_that_is_out_of_range_is_a_failure() {
    for time in [-0.5, f64::NAN, f64::INFINITY] {
        let reason = outcome(Analysis {
            marks: vec![marker(0.0), marker(time)],
            ..Analysis::default()
        })
        .unwrap_err();
        assert_eq!(
            reason,
            format!(
                "the analyzer gave a marker at {time} s. A time must be finite and not below \
                 zero. Tell the author of the plugin."
            )
        );
    }
    for value in [f64::NAN, f64::NEG_INFINITY] {
        // The plugin gives the name, thus the reason holds the place and not a
        // text with no limit.
        let reason = outcome(Analysis {
            metrics: vec![metric(1.0), metric(value), metric(2.0)],
            ..Analysis::default()
        })
        .unwrap_err();
        assert_eq!(
            reason,
            format!(
                "the analyzer gave the value {value} for metric 2 of 3. A value must be \
                 finite. Tell the author of the plugin."
            )
        );
    }
}

#[test]
fn an_answer_with_too_many_items_is_a_failure() {
    let most = Analysis {
        marks: vec![marker(1.0); MAX_ANSWER_ITEMS],
        metrics: vec![metric(1.0); MAX_ANSWER_ITEMS],
    };
    assert_eq!(outcome(most.clone()), Ok(most.clone()));

    let mut marks = most.clone();
    marks.marks.push(marker(1.0));
    assert_eq!(
        outcome(marks).unwrap_err(),
        "the analyzer gave 10001 markers, and the most is 10000. Change its options to get \
         fewer, or tell the author of the plugin."
    );
    let mut metrics = most;
    metrics.metrics.push(metric(1.0));
    assert_eq!(
        outcome(metrics).unwrap_err(),
        "the analyzer gave 10001 metrics, and the most is 10000. Change its options to get \
         fewer, or tell the author of the plugin."
    );
}
