#!/usr/bin/env bash
# Vercel's ignored build step, set in vercel.json. Vercel runs it in `site` before each
# build: exit 0 skips the deploy, any other exit builds. The site builds only from this
# folder, so a push that changes nothing here does not deploy.
#
# It compares with the commit of the branch's last deploy, or the parent commit on a
# branch's first deploy. If git cannot tell, for example in a shallow clone, it builds.
set -u

base="${VERCEL_GIT_PREVIOUS_SHA:-HEAD^}"
git diff --quiet "$base" HEAD -- .
status=$?

case "$status" in
  0) echo "no change under site/ since $base, skipping the deploy" ;;
  1) echo "site/ changed since $base, deploying" ;;
  *) echo "could not compare with $base, deploying" ;;
esac
exit "$status"
