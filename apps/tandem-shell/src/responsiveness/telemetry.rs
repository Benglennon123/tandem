//! The `responsiveness_sampled` event's totals, from one tally. Counts and
//! milliseconds only.

use tandem_responsiveness::{Histogram, Tally};
use tandem_telemetry::Responsiveness;

/// The totals of `tally`.
pub(super) fn totals(tally: &Tally) -> Responsiveness {
    let mut lag = Histogram::default();
    let mut slow_inputs = 0;
    for input in tally.inputs.values() {
        lag.merge(&input.lag);
        slow_inputs += input.slow;
    }
    let mut actions = Histogram::default();
    for action in tally.actions.values() {
        actions.merge(&action.to_frame);
    }
    let mut inp = Histogram::default();
    let mut page_views = 0;
    for page in tally.pages.values() {
        inp.merge(&page.inp);
        page_views += page.views;
    }
    let (interactions, instant) = tally.interactions();
    let instant_pct = (instant * 100).checked_div(interactions).unwrap_or(0);
    Responsiveness {
        interactions,
        instant_pct,
        input_events: lag.count,
        slow_inputs,
        input_lag_p95_ms: lag.percentile_ms(95),
        actions: actions.count,
        action_p50_ms: actions.percentile_ms(50),
        action_p95_ms: actions.percentile_ms(95),
        hangs: tally.hangs.lengths.count,
        hang_max_ms: tally.hangs.lengths.max_us / 1000,
        page_views,
        inp_p75_ms: (!inp.is_empty()).then(|| inp.percentile_ms(75)),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tandem_responsiveness::{Action, Hang, Input, PageView};

    use super::*;

    #[test]
    fn totals_sum_every_kind() {
        let mut t = Tally::starting(0, 1);
        t.input(
            Input::Key,
            Duration::from_millis(2),
            Duration::from_millis(1),
        );
        t.input(
            Input::Click,
            Duration::from_millis(12),
            Duration::from_millis(1),
        );
        t.action(Action::TabSwitch, Some(Duration::from_millis(30)));
        t.action(Action::CloseTab, Some(Duration::from_millis(70)));
        t.hang(Hang {
            at: 1,
            ms: 140,
            during: "render".into(),
        });
        t.page(
            "example.com",
            &PageView {
                count: 2,
                interactions: vec![120],
                ..PageView::default()
            },
        );
        let r = totals(&t);
        assert_eq!(r.input_events, 2);
        assert_eq!(r.slow_inputs, 1);
        assert_eq!(r.actions, 2);
        assert_eq!(r.hangs, 1);
        assert_eq!(r.hang_max_ms, 140);
        assert_eq!(r.page_views, 1);
        assert_eq!(r.inp_p75_ms, Some(120));
        // Two actions and two page interactions; the tab switch and the short
        // page interaction were under 50 ms.
        assert_eq!((r.interactions, r.instant_pct), (4, 50));
    }

    #[test]
    fn nothing_has_no_inp() {
        assert_eq!(totals(&Tally::default()).inp_p75_ms, None);
    }
}
