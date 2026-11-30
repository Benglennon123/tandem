#!/bin/sh
# The WebArena-Verified sites, in Docker on this Mac, for `just bench-webarena`.
#
#   bench/scripts/webarena.sh pull    # download the four images once: 33 GB, 56 GB unpacked
#   bench/scripts/webarena.sh start   # start them and wait until each answers
#   bench/scripts/webarena.sh check   # fail unless every site answers
#   bench/scripts/webarena.sh reset   # throw away every change: new containers from the images
#   bench/scripts/webarena.sh stop    # remove the containers
#
# The images are the optimized ones WebArena-Verified publishes (hub.docker.com/u/am1n3e),
# pinned to 0.1.0. They are amd64 only, so on Apple silicon Docker runs them in Rosetta.
# Each site keeps its state in its container, not a volume, so a new container is a clean
# site. Wikipedia and Map are left out. See bench/docs/methodology.md.
set -eu

# name, image, host port, container port, control port. The sites' own links name these
# host ports, so keep them.
SITES="gitlab am1n3e/webarena-verified-gitlab:0.1.0 8023 8023 8024
shopping_admin am1n3e/webarena-verified-shopping_admin:0.1.0 7780 80 7781
reddit am1n3e/webarena-verified-reddit:0.1.0 9999 80 9998
shopping am1n3e/webarena-verified-shopping:0.1.0 7770 80 7771"

# How long to wait for a site to answer. GitLab takes several minutes from cold.
WAIT_SECONDS=${WEBARENA_WAIT_SECONDS:-900}

each() {
  echo "$SITES" | while read -r name image port inner ctrl; do
    "$@" "$name" "$image" "$port" "$inner" "$ctrl"
  done
}

need_docker() {
  if ! docker info >/dev/null 2>&1; then
    echo "webarena: Docker is not running. Start Docker Desktop first." >&2
    exit 1
  fi
}

pull_one() { docker pull --platform linux/amd64 "$2"; }

start_one() {
  if docker ps --format '{{.Names}}' | grep -qx "webarena-verified-$1"; then
    echo "webarena: $1 already runs"
    return
  fi
  docker rm -f "webarena-verified-$1" >/dev/null 2>&1 || true
  docker run -d --platform linux/amd64 --name "webarena-verified-$1" -p "$3:$4" -p "$5:8877" "$2" >/dev/null
  echo "webarena: started $1 on http://localhost:$3"
}

# A site answers once its front page returns anything but a server error.
answers() {
  code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 10 "http://localhost:$1/" || true)
  [ -n "$code" ] && [ "$code" != "000" ] && [ "$code" -lt 500 ]
}

wait_one() {
  waited=0
  until answers "$3"; do
    if [ "$waited" -ge "$WAIT_SECONDS" ]; then
      echo "webarena: $1 did not answer on port $3 in $WAIT_SECONDS s. See docker logs webarena-verified-$1" >&2
      exit 1
    fi
    sleep 10
    waited=$((waited + 10))
  done
  echo "webarena: $1 answers"
}

check_one() {
  if ! answers "$3"; then
    echo "webarena: $1 does not answer on http://localhost:$3. Run bench/scripts/webarena.sh start" >&2
    exit 1
  fi
}

stop_one() { docker rm -f "webarena-verified-$1" >/dev/null 2>&1 || true; }

case "${1:-}" in
  pull) need_docker; each pull_one ;;
  start) need_docker; each start_one; each wait_one ;;
  check) each check_one; echo "webarena: every site answers" ;;
  reset) need_docker; each stop_one; each start_one; each wait_one ;;
  stop) need_docker; each stop_one ;;
  *) sed -n '2,13p' "$0" >&2; exit 2 ;;
esac
