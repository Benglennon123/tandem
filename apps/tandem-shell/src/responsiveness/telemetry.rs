//! The `responsiveness_sampled`, `load_phases` and `pages_served` events' totals,
//! from one tally.
//! Counts and milliseconds, plus where the longest felt hang sat and its module in
//! tandem. Never a site.

use tandem_responsiveness::load::LoadTally;
use tandem_responsiveness::stack::module_of;
use tandem_responsiveness::{Histogram, LoadKind, Phase, Place, Served, Shown, Tally};
use tandem_telemetry::{LoadPhases, PagesServed, Responsiveness};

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
    let longest_front = tally
        .hangs
        .kept
        .iter()
        .filter(|h| h.shown == Shown::Front)
        .max_by_key(|h| h.ms);
    let mut hang_places = [0; tandem_telemetry::HANG_PLACES.len()];
    for (slot, name) in hang_places.iter_mut().zip(tandem_telemetry::HANG_PLACES) {
        *slot = Place::ALL
            .iter()
            .find(|p| p.name() == name)
            .and_then(|p| tally.hangs.places.get(p))
            .copied()
            .unwrap_or(0);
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
        hangs_front: tally.hangs.front.count,
        hang_front_max_ms: tally.hangs.front.max_us / 1000,
        hang_places,
        hang_front_place: longest_front.map(|h| h.place.name()),
        hang_front_module: longest_front
            .and_then(|h| h.culprit.as_deref())
            .and_then(module_of),
        page_views,
        inp_p75_ms: (!inp.is_empty()).then(|| inp.percentile_ms(75)),
    }
}

/// Where page load time went in `tally`, across sites. None if nothing loaded.
pub(super) fn load_phases(tally: &Tally) -> Option<LoadPhases> {
    let mut all = LoadTally::default();
    for site in tally.loads.values() {
        all.merge(site);
    }
    if all.count == 0 {
        return None;
    }
    let kind = |k| all.kinds.get(&k).copied().unwrap_or(0);
    let mut phases = [None; 9];
    for (slot, name) in phases.iter_mut().zip(tandem_telemetry::LOAD_PHASES) {
        *slot = Phase::ALL
            .iter()
            .find(|p| p.name() == name)
            .and_then(|p| all.phases.get(p))
            .map(|h| (h.percentile_ms(50), h.percentile_ms(90)));
    }
    Some(LoadPhases {
        loads: all.count,
        reloads: kind(LoadKind::Reload),
        back_forward: kind(LoadKind::BackForward),
        prerendered: kind(LoadKind::Prerender),
        cached: all.cached,
        phases,
    })
}

/// How the pages in `tally` were served. None if no page was.
pub(super) fn pages_served(tally: &Tally) -> Option<PagesServed> {
    let served = &tally.served;
    if served.is_empty() {
        return None;
    }
    let mut p = PagesServed::default();
    for (i, name) in tandem_telemetry::SERVED_SOURCES.iter().enumerate() {
        let Some(source) = Served::ALL.iter().find(|s| s.name() == *name) else {
            continue;
        };
        if let Some(slot) = p.counts.get_mut(i) {
            *slot = served.count(*source);
        }
        if let Some(slot) = p.waits.get_mut(i) {
            *slot = served
                .waits
                .get(source)
                .filter(|h| !h.is_empty())
                .map(|h| (h.percentile_ms(50), h.percentile_ms(90)));
        }
    }
    Some(p)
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
            shown: Shown::Front,
            place: Place::Tandem,
            culprit: Some("tandem_ui_mac::mac::controller::State::render".into()),
            ..Hang::default()
        });
        t.hang(Hang {
            at: 2,
            ms: 900,
            during: "other".into(),
            shown: Shown::Hidden,
            place: Place::Waiting,
            ..Hang::default()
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
        assert_eq!(r.hangs, 2);
        assert_eq!(r.hang_max_ms, 900);
        // Only the hang in front was felt.
        assert_eq!((r.hangs_front, r.hang_front_max_ms), (1, 140));
        assert_eq!(r.hang_places, [1, 1, 0, 0, 0, 0, 0]);
        assert_eq!(r.hang_front_place, Some("tandem"));
        assert_eq!(
            r.hang_front_module.as_deref(),
            Some("tandem_ui_mac::mac::controller")
        );
        assert_eq!(r.page_views, 1);
        assert_eq!(r.inp_p75_ms, Some(120));
        // Two actions and two page interactions; the tab switch and the short
        // page interaction were under 50 ms.
        assert_eq!((r.interactions, r.instant_pct), (4, 50));
    }

    #[test]
    fn load_phases_sum_every_site() {
        let mut t = Tally::starting(0, 1);
        assert_eq!(load_phases(&t), None);
        let mut load = tandem_responsiveness::PageLoad {
            kind: LoadKind::Prerender,
            cached: true,
            ..Default::default()
        };
        load.phases.insert(Phase::FirstPaint, 40);
        t.load("a.com", &load);
        load.kind = LoadKind::Reload;
        load.phases.insert(Phase::Server, 300);
        t.load("b.com", &load);
        let p = load_phases(&t).unwrap_or_default();
        assert_eq!((p.loads, p.prerendered, p.reloads, p.cached), (2, 1, 1, 2));
        assert_eq!(p.phases[0], None);
        assert!(p.phases[3].is_some_and(|(p50, _)| p50 >= 290));
        assert!(p.phases[6].is_some());
    }

    #[test]
    fn pages_served_follow_the_telemetry_order() {
        let mut t = Tally::starting(0, 1);
        assert_eq!(pages_served(&t), None);
        t.served(Served::AheadHover, Some(Duration::ZERO));
        t.served(Served::Frame, None);
        t.served(Served::Cold, Some(Duration::from_millis(900)));
        let p = pages_served(&t).unwrap_or_default();
        assert_eq!(p.counts, [0, 1, 0, 0, 0, 1, 0, 0, 1]);
        assert_eq!(p.waits[1], Some((0, 0)));
        assert_eq!(p.waits[5], None);
        assert!(p.waits[8].is_some_and(|(p50, _)| p50 >= 870));
        // Every source has a slot by the same name.
        for s in Served::ALL {
            assert!(tandem_telemetry::SERVED_SOURCES.contains(&s.name()));
        }
    }

    #[test]
    fn nothing_has_no_inp() {
        assert_eq!(totals(&Tally::default()).inp_p75_ms, None);
    }
}
