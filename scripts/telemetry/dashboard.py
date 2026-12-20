#!/usr/bin/env python3
"""Makes the tandem usage dashboard in PostHog: one insight per question in
docs/telemetry.md, each a HogQL query over release builds only.

Usage:
  POSTHOG_PROJECT=... POSTHOG_PERSONAL_API_KEY=phx_... scripts/telemetry/dashboard.py
  scripts/telemetry/dashboard.py --print     # print the queries, send nothing

The project is the PostHog project ID. The key is a personal API key with
dashboard and insight write access. Both are read from the environment only and
never written down. Run it once. Running it again makes a second dashboard.
"""

import json
import os
import sys
import urllib.request

HOST = os.environ.get("POSTHOG_HOST", "https://eu.posthog.com")
PROJECT = os.environ.get("POSTHOG_PROJECT")

# Every query counts people on release builds only: not the maker's Macs, test
# runs or CI runners. Events from before install_kind existed count as people.
# Swap channel to 'dev', or install_kind to 'maker', to see our own.
RELEASE = (
    "properties.channel = 'release'"
    " AND coalesce(properties.install_kind, 'person') = 'person'"
)

INSIGHTS = [
    (
        "1. Who stays: active installs",
        "Daily and weekly active installs.",
        f"""
SELECT toStartOfDay(timestamp) AS day,
       uniq(distinct_id) AS daily_active,
       (SELECT uniq(distinct_id) FROM events
        WHERE {RELEASE} AND timestamp > now() - INTERVAL 7 DAY) AS weekly_active_now
FROM events
WHERE {RELEASE} AND timestamp > now() - INTERVAL 60 DAY
GROUP BY day ORDER BY day
""",
    ),
    (
        "1. Who stays: days used per week",
        "How many installs used tandem on 1 to 7 days of the last week.",
        f"""
SELECT days, count() AS installs FROM (
  SELECT distinct_id, uniq(toDate(timestamp)) AS days FROM events
  WHERE {RELEASE} AND timestamp > now() - INTERVAL 7 DAY
  GROUP BY distinct_id
) GROUP BY days ORDER BY days
""",
    ),
    (
        "1. Who stays: retention by week since install",
        "Installs active in each week of their life. install_week 0 is the first week.",
        f"""
SELECT toInt(properties.install_week) AS install_week, uniq(distinct_id) AS active_installs
FROM events
WHERE {RELEASE} AND event = 'app_started' AND timestamp > now() - INTERVAL 180 DAY
GROUP BY install_week ORDER BY install_week
""",
    ),
    (
        "1. Who stays: session length",
        "Minutes from first to last event in a launch, by percentile, per week.",
        f"""
SELECT toStartOfWeek(start) AS week,
       quantile(0.5)(minutes) AS p50_minutes,
       quantile(0.9)(minutes) AS p90_minutes,
       count() AS sessions
FROM (
  SELECT properties.$session_id AS s, min(timestamp) AS start,
         dateDiff('minute', min(timestamp), max(timestamp)) AS minutes
  FROM events WHERE {RELEASE} AND timestamp > now() - INTERVAL 60 DAY
  GROUP BY s
) GROUP BY week ORDER BY week
""",
    ),
    (
        "1. Who stays: default browser and where they came from",
        "From each install's latest daily summary.",
        f"""
SELECT argMax(properties.default_browser, timestamp) AS default_browser,
       argMax(properties.imported_from, timestamp) AS imported_from,
       count() AS installs
FROM events
WHERE {RELEASE} AND event = 'usage_daily' AND timestamp > now() - INTERVAL 30 DAY
GROUP BY distinct_id
""",
    ),
    (
        "2. What gets used: features and the cut list",
        "Each command, feature and menu item: uses, installs, and installs that used it on one day only.",
        f"""
SELECT feature, sum(n) AS uses, count() AS installs,
       countIf(days = 1) AS used_one_day_only,
       sumIf(n, via = 'keyboard') AS by_keyboard
FROM (
  SELECT multiIf(event = 'command_used', concat('command:', properties.command),
                 event = 'feature_used', concat('feature:', properties.feature),
                 concat('menu:', properties.action)) AS feature,
         distinct_id, any(properties.via) AS via,
         count() AS n, uniq(toDate(timestamp)) AS days
  FROM events
  WHERE {RELEASE} AND event IN ('command_used', 'feature_used', 'tab_menu_used')
    AND timestamp > now() - INTERVAL 30 DAY
  GROUP BY feature, distinct_id
) GROUP BY feature ORDER BY installs DESC, uses DESC
""",
    ),
    (
        "2. What gets used: what profiles keep",
        "Share of installs whose latest daily summary has each feature in use.",
        f"""
SELECT count() AS installs,
       countIf(spaces > 1) AS more_than_one_space,
       countIf(essentials > 0) AS essentials,
       countIf(pinned > 0) AS pinned,
       countIf(folders > 0) AS folders,
       countIf(web_panels > 0) AS web_panels,
       countIf(tailors > 0) AS tailors,
       countIf(site_rules > 0) AS site_rules,
       countIf(blocking) AS blocking_on,
       countIf(archive > 0) AS auto_archive_on,
       countIf(unload) AS unload_on
FROM (
  SELECT distinct_id,
         argMax(toInt(properties.spaces), timestamp) AS spaces,
         argMax(toInt(properties.essentials), timestamp) AS essentials,
         argMax(toInt(properties.pinned), timestamp) AS pinned,
         argMax(toInt(properties.folders), timestamp) AS folders,
         argMax(toInt(properties.web_panels), timestamp) AS web_panels,
         argMax(toInt(properties.tailors), timestamp) AS tailors,
         argMax(toInt(properties.site_rules), timestamp) AS site_rules,
         argMax(properties.blocking = 'true', timestamp) AS blocking,
         argMax(ifNull(toInt(properties.archive_after_hours), 0), timestamp) AS archive,
         argMax(properties.unload_idle = 'true', timestamp) AS unload
  FROM events
  WHERE {RELEASE} AND event = 'usage_daily' AND timestamp > now() - INTERVAL 30 DAY
  GROUP BY distinct_id
)
""",
    ),
    (
        "3. Agent loop: sessions by client",
        "Agent connections a day, by MCP client bucket.",
        f"""
SELECT toStartOfDay(timestamp) AS day, properties.client AS client, count() AS sessions,
       uniq(distinct_id) AS installs
FROM events
WHERE {RELEASE} AND event = 'agent_connected' AND timestamp > now() - INTERVAL 60 DAY
GROUP BY day, client ORDER BY day, sessions DESC
""",
    ),
    (
        "3. Agent loop: execute runs and how they end",
        "Scripts a day, the share that worked, failures by kind, and the call that threw.",
        f"""
SELECT toStartOfDay(timestamp) AS day, count() AS runs,
       round(countIf(properties.ok = 'true') / count(), 3) AS ok_rate,
       countIf(properties.error = 'api') AS api_errors,
       countIf(properties.error = 'timeout') AS timeouts,
       countIf(properties.error IN ('syntax', 'type', 'reference', 'thrown')) AS script_errors,
       topK(3)(properties.failed_op) AS top_failed_ops,
       sum(toInt(properties.op_openTab)) AS tabs_opened,
       sum(toInt(properties.op_takeTab)) AS tabs_taken,
       sum(toInt(properties.op_requestHuman)) AS handoffs,
       countIf(properties.signed_in = 'true') AS on_signed_in_site,
       countIf(properties.signed_in = 'false') AS on_signed_out_site
FROM events
WHERE {RELEASE} AND event = 'agent_script_ran' AND timestamp > now() - INTERVAL 60 DAY
GROUP BY day ORDER BY day
""",
    ),
    (
        "3. Agent loop: hand-offs and takeovers",
        "How requests for the human end and how long they wait, and takeovers by the agent's last tool.",
        f"""
SELECT event, properties.by AS by, properties.wait AS wait,
       properties.to AS to, properties.last_tool AS last_tool, count() AS n
FROM events
WHERE {RELEASE} AND event IN ('human_request_resolved', 'control_changed')
  AND timestamp > now() - INTERVAL 60 DAY
GROUP BY event, by, wait, to, last_tool ORDER BY n DESC
""",
    ),
    (
        "4. What hurts: build this next",
        "Hangs, crashes, failed loads, missing features, quick reopens, early quits and slow launches, per 100 launches.",
        f"""
WITH (SELECT count() FROM events WHERE {RELEASE} AND event = 'app_started'
      AND timestamp > now() - INTERVAL 30 DAY) AS launches
SELECT signal, count() AS n, round(100 * count() / greatest(launches, 1), 1) AS per_100_launches,
       uniq(distinct_id) AS installs
FROM (
  SELECT distinct_id, multiIf(
    event = 'page_unresponsive', concat('hang:', properties.ended),
    event = 'page_crashed', 'page_crashed',
    event = '$exception', concat('crash:', properties.crate),
    event = 'page_load_failed', concat('load_failed:', properties.kind),
    event = 'missing_feature', concat('missing:', properties.feature),
    event = 'tab_reopened', concat('reopened:', properties.since_close),
    event = 'app_quit' AND toInt(properties.minutes) < 2, 'quit_within_2_min',
    event = 'app_launched' AND properties.slow = 'true', 'slow_launch',
    '') AS signal
  FROM events
  WHERE {RELEASE} AND timestamp > now() - INTERVAL 30 DAY
    AND event IN ('page_unresponsive', 'page_crashed', '$exception', 'page_load_failed',
                  'missing_feature', 'tab_reopened', 'app_quit', 'app_launched')
) WHERE signal != '' GROUP BY signal ORDER BY n DESC
""",
    ),
    (
        "4. What hurts: crash-free launches",
        "Share of launches whose run before ended normally.",
        f"""
SELECT toStartOfWeek(timestamp) AS week,
       countIf(properties.previous_exit = 'clean')
         / greatest(countIf(properties.previous_exit IN ('clean', 'unclean')), 1) AS crash_free
FROM events
WHERE {RELEASE} AND event = 'app_started' AND timestamp > now() - INTERVAL 90 DAY
GROUP BY week ORDER BY week
""",
    ),
    (
        "5. Performance as felt",
        "Launch time, input lag, INP and memory by percentile, per day.",
        f"""
SELECT toStartOfDay(timestamp) AS day,
       quantileIf(0.5)(toFloat(properties.launch_ms), event = 'app_launched') AS launch_p50_ms,
       quantileIf(0.9)(toFloat(properties.launch_ms), event = 'app_launched') AS launch_p90_ms,
       quantileIf(0.9)(toFloat(properties.input_lag_p95_ms), event = 'responsiveness_sampled') AS input_lag_p95_ms,
       quantileIf(0.75)(toFloat(properties.inp_p75_ms), event = 'responsiveness_sampled') AS inp_p75_ms,
       quantileIf(0.5)(toFloat(properties.total_mb), event = 'resources_sampled') AS memory_p50_mb,
       quantileIf(0.9)(toFloat(properties.total_mb), event = 'resources_sampled') AS memory_p90_mb
FROM events
WHERE {RELEASE} AND timestamp > now() - INTERVAL 60 DAY
  AND event IN ('app_launched', 'responsiveness_sampled', 'resources_sampled')
GROUP BY day ORDER BY day
""",
    ),
    (
        "5. Performance as felt: pages served",
        "How the pages people waited on were served, per week: loaded ahead, prerendered, "
        "prefetched, from a cache, under a frame, or over the network.",
        f"""
SELECT toStartOfWeek(timestamp) AS week,
       sum(toInt(properties.pages)) AS pages,
       sum(toInt(properties.ahead_commandbar)) AS ahead_commandbar,
       sum(toInt(properties.ahead_hover)) AS ahead_hover,
       sum(toInt(properties.prerender)) AS prerender,
       sum(toInt(properties.prefetch)) AS prefetch,
       sum(toInt(properties.bfcache)) AS bfcache,
       sum(toInt(properties.frame)) AS frame,
       sum(toInt(properties.http_cache)) AS http_cache,
       sum(toInt(properties.warm)) AS warm,
       sum(toInt(properties.cold)) AS cold
FROM events
WHERE {RELEASE} AND event = 'pages_served' AND timestamp > now() - INTERVAL 90 DAY
GROUP BY week ORDER BY week
""",
    ),
]


def call(method, path, body, key):
    req = urllib.request.Request(
        f"{HOST}/api/projects/{PROJECT}/{path}",
        data=json.dumps(body).encode(),
        method=method,
        headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req) as resp:
        return json.load(resp)


def main():
    if "--print" in sys.argv:
        for name, _, query in INSIGHTS:
            print(f"-- {name}\n{query.strip()}\n")
        return
    key = os.environ.get("POSTHOG_PERSONAL_API_KEY")
    if not key:
        sys.exit("set POSTHOG_PERSONAL_API_KEY to a personal API key with dashboard write access")
    if not PROJECT:
        sys.exit("set POSTHOG_PROJECT to the ID of the PostHog project to make the dashboard in")
    dashboard = call(
        "POST",
        "dashboards/",
        {
            "name": "tandem usage",
            "description": "One insight per question in docs/telemetry.md. Release builds only.",
        },
        key,
    )
    for name, description, query in INSIGHTS:
        call(
            "POST",
            "insights/",
            {
                "name": name,
                "description": description,
                "dashboards": [dashboard["id"]],
                "query": {
                    "kind": "DataVisualizationNode",
                    "source": {"kind": "HogQLQuery", "query": query.strip()},
                },
            },
            key,
        )
    print(f"{HOST}/project/{PROJECT}/dashboard/{dashboard['id']}")


if __name__ == "__main__":
    main()
