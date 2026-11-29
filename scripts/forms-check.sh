#!/usr/bin/env bash
# Checks the keyboard and form tools in a background app, against the fixtures.
#
#   just agentbench-serve &   # in another shell, or in the background
#   scripts/forms-check.sh [--app PATH]
#
# Fills preferences, a note, a custom combobox, an ARIA slider and a job form with
# fillForm, typeText, selectOption, pressKey and uploadFile, in execute calls through
# scripts/agent-check.py (open -g, TANDEM_LAUNCH_BACKGROUND=1, temp profile, SIGTERM).
# It uploads a file it just downloaded, and checks refused uploads fail. Then it asks
# the fixture server whether each task's form arrived as expected.
set -euo pipefail
cd "$(dirname "$0")/.."

B=${TANDEM_BENCH_URL:-http://127.0.0.1:8740}
FILES=$PWD/apps/tandem-agentbench/files
start() { curl -fsS -o /dev/null -w "%{redirect_url}" "$B/__bench/start/$1"; }
# One execute call. `L(role, name)` is the ref of the one node with that role and name.
js() { echo "js:const L = (role, name) => tandem.locate(tab, { role, name }).ref; $1"; }
nav() { js "tandem.navigate(tab, '$1'); return 1;"; }

TASKS="form-check form-editable form-combobox ui-slider form-upload"
for t in $TASKS; do
    eval "url_${t//-/_}=\$(start $t)"
done

TANDEM_UPLOAD_DIRS=$FILES python3 scripts/agent-check.py "$@" \
    "$(nav "$url_form_check")" \
    "$(js "tandem.fillForm(tab, [{ ref: L('checkbox', 'Weekly news'), value: false }, { ref: L('checkbox', 'Product releases'), value: true }, { ref: L('checkbox', 'Events'), value: true }, { ref: L('checkbox', 'Partner'), value: false }, { ref: L('radio', 'Weekly'), value: true }]); return tandem.click(tab, L('button', 'Save'));")" \
    "$(nav "$url_form_editable")" \
    "$(js "tandem.typeText(tab, L('textbox', 'Title'), 'Grocer'); tandem.typeText(tab, L('textbox', 'Title'), 'ies', { mode: 'append' }); tandem.typeText(tab, L('textbox', 'Body'), 'eggs, flour, butter'); return tandem.click(tab, L('button', 'Save'));")" \
    "$(nav "$url_form_combobox")" \
    "$(js "return tandem.selectOption(tab, L('combobox', 'To'), ['Portland, Maine']);")" \
    "!$(js "return tandem.selectOption(tab, L('combobox', 'Depart'), ['June']);")" \
    "$(js "tandem.fillForm(tab, [{ ref: L('combobox', 'Depart'), value: 'March' }]); return tandem.click(tab, L('button', 'Search'));")" \
    "$(nav "$url_ui_slider")" \
    "$(js "tandem.fillForm(tab, [{ ref: L('slider', 'Target'), value: 21 }]); tandem.pressKey(tab, 'ArrowRight', { ref: L('slider', 'Target') }); return tandem.click(tab, L('button', 'Set'));")" \
    "$(nav "$B/r/forms-check/flow/reports/")" \
    "$(js "return tandem.click(tab, L('link', 'Download CSV'));")" \
    "$(nav "$url_form_upload")" \
    "!$(js "return tandem.uploadFile(tab, L('button', 'CV'), ['/etc/hosts']);")" \
    "!$(js "return tandem.uploadFile(tab, L('textbox', 'Full name'), ['$FILES/cv-ada-lovelace.txt']);")" \
    "$(js "return tandem.uploadFile(tab, L('button', 'CV'), ['\$profile/agent-downloads/\$file']);")" \
    "$(js "tandem.uploadFile(tab, L('button', 'CV'), ['$FILES/cv-ada-lovelace.txt']); tandem.fillForm(tab, [{ ref: L('textbox', 'Full name'), value: 'Ada Lovelace' }, { ref: L('textbox', 'Email'), value: 'ada@example.com' }]); return tandem.click(tab, L('button', 'Submit'));")"

ok=0
for t in $TASKS; do
    var=url_${t//-/_}
    run=$(echo "${!var}" | sed -E 's#.*/r/([^/]+)/.*#\1#')
    result=$(curl -fsS "$B/__bench/runs/$run/check/$t")
    echo "$t: $result"
    [[ $result == *'"passed":true'* ]] || ok=1
done
exit $ok
