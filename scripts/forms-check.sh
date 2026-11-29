#!/usr/bin/env bash
# Checks the keyboard and form tools in a background app, against the fixtures.
#
#   just agentbench-serve &   # in another shell, or in the background
#   scripts/forms-check.sh [--app PATH]
#
# Fills preferences, a note, a custom combobox, an ARIA slider and a job form with
# fill_form, type_text, select_option, press_key and upload_file, through
# scripts/agent-check.py (open -g, TANDEM_LAUNCH_BACKGROUND=1, temp profile, SIGTERM).
# It uploads a file it just downloaded, and checks refused uploads fail. Then it asks
# the fixture server whether each task's form arrived as expected.
set -euo pipefail
cd "$(dirname "$0")/.."

B=${TANDEM_BENCH_URL:-http://127.0.0.1:8740}
FILES=$PWD/apps/tandem-agentbench/files
start() { curl -fsS -o /dev/null -w "%{redirect_url}" "$B/__bench/start/$1"; }
nav() { echo "navigate:{\"tab\":\"\$tab\",\"url\":\"$1\"}"; }

TASKS="form-check form-editable form-combobox ui-slider form-upload"
for t in $TASKS; do
    eval "url_${t//-/_}=\$(start $t)"
done

TANDEM_UPLOAD_DIRS=$FILES python3 scripts/agent-check.py "$@" open_tab \
    "$(nav "$url_form_check")" 'snapshot:{"tab":"$tab"}' \
    'fill_form:{"tab":"$tab","fields":[{"ref":"${checkbox Weekly news}","value":false},{"ref":"${checkbox Product releases}","value":true},{"ref":"${checkbox Events}","value":true},{"ref":"${checkbox Partner}","value":false},{"ref":"${radio Weekly}","value":true}]}' \
    'click:{"tab":"$tab","ref":"${button Save}"}' \
    "$(nav "$url_form_editable")" 'snapshot:{"tab":"$tab"}' \
    'type_text:{"tab":"$tab","ref":"${textbox Title}","text":"Grocer"}' \
    'type_text:{"tab":"$tab","ref":"${textbox Title}","text":"ies","mode":"append"}' \
    'type_text:{"tab":"$tab","ref":"${textbox Body}","text":"eggs, flour, butter"}' \
    'click:{"tab":"$tab","ref":"${button Save}"}' \
    "$(nav "$url_form_combobox")" 'snapshot:{"tab":"$tab"}' \
    'select_option:{"tab":"$tab","ref":"${combobox To}","values":["Portland, Maine"]}' \
    '!select_option:{"tab":"$tab","ref":"${combobox Depart}","values":["June"]}' \
    'fill_form:{"tab":"$tab","fields":[{"ref":"${combobox Depart}","value":"March"}]}' \
    'click:{"tab":"$tab","ref":"${button Search}"}' \
    "$(nav "$url_ui_slider")" 'snapshot:{"tab":"$tab"}' \
    'fill_form:{"tab":"$tab","fields":[{"ref":"${slider Target}","value":21}]}' \
    'press_key:{"tab":"$tab","key":"ArrowRight","ref":"${slider Target}"}' \
    'click:{"tab":"$tab","ref":"${button Set}"}' \
    "$(nav "$B/r/forms-check/flow/reports/")" 'snapshot:{"tab":"$tab"}' \
    'click:{"tab":"$tab","ref":"${link Download CSV}"}' \
    "$(nav "$url_form_upload")" 'snapshot:{"tab":"$tab"}' \
    '!upload_file:{"tab":"$tab","ref":"${button CV}","paths":["/etc/hosts"]}' \
    '!upload_file:{"tab":"$tab","ref":"${textbox Full name}","paths":["'"$FILES"'/cv-ada-lovelace.txt"]}' \
    'upload_file:{"tab":"$tab","ref":"${button CV}","paths":["$profile/agent-downloads/$file"]}' \
    'upload_file:{"tab":"$tab","ref":"${button CV}","paths":["'"$FILES"'/cv-ada-lovelace.txt"]}' \
    'fill_form:{"tab":"$tab","fields":[{"ref":"${textbox Full name}","value":"Ada Lovelace"},{"ref":"${textbox Email}","value":"ada@example.com"}]}' \
    'click:{"tab":"$tab","ref":"${button Submit}"}'

ok=0
for t in $TASKS; do
    var=url_${t//-/_}
    run=$(echo "${!var}" | sed -E 's#.*/r/([^/]+)/.*#\1#')
    result=$(curl -fsS "$B/__bench/runs/$run/check/$t")
    echo "$t: $result"
    [[ $result == *'"passed":true'* ]] || ok=1
done
exit $ok
