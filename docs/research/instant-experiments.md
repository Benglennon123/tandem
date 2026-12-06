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

Status: merged in #339.

### Wired into the command bar, behind `TANDEM_PREDICT_AHEAD=1`

What: with the flag on, the blend's confidence decides whether the command bar loads its top match ahead, in place of ADR 0054's visits and frecency rule. The other gates of 0054 stay: a new tab, two characters typed that start the address, no action words. Off, 0054's rule decides, as before. One model serves every window. A worker builds it from the human's last 10,000 visits at launch, each new human visit joins it, and clearing history clears it and builds it again. Until it is ready, 0054's rule decides.

Memory: the model for the 4149 visit history (3822 pages) holds 2.9 MB of heap, counted by an allocator in `just predict-replay`, and builds in 3 to 4 ms. About 750 bytes a page, so at most about 7.5 MB at launch with the 10,000 visit cap. Each new page in a session adds about 750 bytes.

Bench: `just instant-bench --phases tabs --ab "TANDEM_PREDICT_AHEAD=0" "TANDEM_PREDICT_AHEAD=1" --rounds 3 --seed-history <history>`, each profile seeded with a copy of the same history, 4 tab sites, 12 navigations per source per arm.

| | typed p50 | typed again p50 | typed again served | memory end | memory peak |
| --- | --- | --- | --- | --- | --- |
| A, 0054 rule | 461 ms | 26 ms | ahead 12 of 12 | 469 MB | 732 MB |
| B, predictor | 445 ms | 26 ms | ahead 12 of 12 | 478 MB | 735 MB |

B minus A: typed again +0 ms at p50 (-5 to +4), memory end +6 MB (+5 to +10), peak +2 MB (-0 to +3). Typed loads nothing ahead in either arm, since the bench's sites are not in the seeded history.

Why level: both rules load the same pages on the bench. A site typed for the third time has 2 visits, so 0054 loads it, and its share, 200 against 1000 set aside for new pages, clears the blend's 0.1 too. The predictor's gain is the pages it does not load, the wasted loads the replay counts, and the bench has no wasted loads to save. The bench shows it costs nothing in speed. Memory is about 6 MB more at the end, the model plus the history read the allocator kept.

Verdict: not merged on the bench, which shows no gain, as the shared rules ask. The branch stays pushed. The replay's case stands: as many hits as 0054 with a third fewer loads ahead. Turning it on is the human's call. The hook for other loads ahead, such as a link under the pointer, is `State::predict_confidence(None, url)` in `mac/controller/predict.rs`.
