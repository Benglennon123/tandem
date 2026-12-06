# Instant round experiments

Findings from the feels-instant round, 2026-12-06. One entry per experiment, winners and losers alike.

## Predicting what to load ahead, tuned in a replay

What: `tandem_ui_mac::model::predict`, a pure predictor with a budget, and `just predict-replay`, which replays a history file through it. Three predictors:

- **command bar (0054)**: ADR 0054's rule, the baseline. Load the top typed match when it has 2 or more visits and frecency of 100 or more.
- **frecency share**: each typed match's share of the frecency of all typed matches, plus a few visits' worth set aside for a page never seen. Most visits go to new pages, so a match seen once is far from sure.
- **blend**: the share mixed with what the human opened after the current page before, and optionally the time of day. With nothing typed it predicts the usual next page from the current one.

Data: the human's everyday history, 4149 human visits, read-only. Only counts and rates leave the replay. The typed replay types each visited page's address one character at a time, loads what the predictor picks after each, and counts a hit when the page is loaded at the last character. History does not say which visits came from the bar, so read the rates as a comparison. 92% of these visits went to a page never seen before, mostly in the imported months, so no predictor from history can hit those. Coverage below is hits per visit to a page seen before.

Method: settings tuned on visits 75% to 87.5% of the way through the history, then checked on the last 12.5%, which they never saw. All repeat visits fall in the last quarter, the months of tandem's own use. One page at a time, 60 MB a page, the ADR 0054 peak.

Typed, 3 characters, on the held-out last 12.5% (519 visits):

| Predictor | Hits | Coverage | Loads | Wasted | Precision | Hits per GB |
| --- | --- | --- | --- | --- | --- | --- |
| command bar (0054) | 106 | 36.6% | 443 | 337 | 23.9% | 4.1 |
| frecency share, new=10, conf 0.1 | 75 | 25.9% | 250 | 175 | 30.0% | 5.1 |
| blend, new=10, next=0.5, conf 0.1 | 108 | 37.2% | 306 | 198 | 35.3% | 6.0 |

Over the whole history the same blend has 117 hits against 114, with 324 loads against 508: 3.8 to 6.2 hits per GB.

On a page, nothing typed: the blend at confidence 0.7 loaded 12 pages on the held-out part and all 12 were opened, 4% of the repeat visits. At 0.3 it hits 9% with 61% precision. The baseline does nothing here.

Picked: **blend**, with novelty 10 visits, next weight 0.5, no time of day, 1 page, confidence 0.1 typed (`Budget::TYPED`) and 0.7 on a page (`Budget::IDLE`). It hits as often as ADR 0054's rule while loading about a third fewer pages, so about a third less memory and fewer requests to sites. The best hits per GB with at least the baseline's hits.

Notes:

- Setting aside visits for a page never seen is what makes confidence usable. Without it, a page seen once that alone matches the typed text gets confidence 1.
- What came next after the current page matters: the share alone loses 30% of the hits.
- Time of day did not help consistently. It found a few more hits but loaded more. Left off.
- Two pages at once never paid: a few more hits for twice the loads.
- One decision takes 0.24 ms in a debug build over 40,000 visits, and about 5 µs on average in release in the replay.
- Not measured: whether the hover worker's link load-ahead gains from the predictor. Neither the predictor nor the replay has a link under the pointer to learn from. The blend trusts it at 0.6, more when history agrees.

Status: the predictor and replay are merged. It is not wired into the chrome yet. The command bar still runs ADR 0054's rule, and `just instant-bench` measures link clicks, not the bar.
