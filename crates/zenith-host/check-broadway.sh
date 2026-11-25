#!/bin/bash
# Checks Zenith's window headless under GTK's Broadway backend, never on the screen: a private
# broadwayd, a scratch zenithd home and port, and five runs of the window: (1) nothing
# answers, so it starts zenithd and shows the shell; (2) zenithd answers, so it starts
# nothing; (3) another program holds the port, so it shows the trouble page and exits 1;
# (4) ZENITH_PORT is not a port, so the same; (5) zenithd is killed while the window is
# open, so the window starts it again. Run 1 is photographed through Broadway's own web
# view. Everything it started is stopped at the end, also when a run fails.
# Usage: crates/zenith-host/check-broadway.sh [SHOT.png]   (default: a scratch shot, removed)
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
DISPLAY_NO=${ZENITH_BROADWAY_DISPLAY:-9}
WEB=$((8080 + DISPLAY_NO))
WORK=$(mktemp -d /tmp/zenith-host-check.XXXXXX)
SHOT=${1:-$WORK/zenith-host-broadway.png}
ZD="" BW="" OTHER="" H=""
finish() {
  for p in $H $ZD $OTHER $BW; do kill "$p" 2>/dev/null || true; done
  # A shot asked for lives outside the scratch folder, so the folder always goes.
  rm -rf "$WORK"
}
trap finish EXIT
fail() { echo "fail: $*"; for f in "$WORK"/*.out; do echo "--- $f"; cat "$f"; done; exit 1; }
free_port() { python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])'; }
wait_for() { # FILE PATTERN SECONDS
  for _ in $(seq $(($3 * 10))); do grep -q "$2" "$1" 2>/dev/null && return 0; sleep 0.1; done
  return 1
}

cd "$ROOT"
cargo build -q --offline -p zenithd -p zenith-host
listening() { ss -ltnH "sport = :$1" | grep -q .; }
if listening "$WEB"; then fail "Broadway's port $WEB is taken; set ZENITH_BROADWAY_DISPLAY"; fi
broadwayd ":$DISPLAY_NO" --port "$WEB" --address 127.0.0.1 >"$WORK/broadwayd.out" 2>&1 &
BW=$!
wait_for "$WORK/broadwayd.out" "Listening" 5 || fail "broadwayd did not start"

PORT=$(free_port)
host() { # NAME EXIT_AFTER_MS [PORT]; at most 60 s
  env -u WAYLAND_DISPLAY -u DISPLAY GDK_BACKEND=broadway BROADWAY_DISPLAY=":$DISPLAY_NO" \
    XDG_CONFIG_HOME="$WORK/config" XDG_DATA_HOME="$WORK/data" XDG_CACHE_HOME="$WORK/cache" \
    XDG_STATE_HOME="$WORK/state" ZENITH_HOME="$WORK/home" ZENITH_PORT="${3:-$PORT}" \
    ZENITH_HOST_EXIT_AFTER_MS="$2" timeout 60 "$ROOT/target/debug/zenith-host" >"$WORK/$1.out" 2>&1
}

# 1: nothing answers: the window starts zenithd and loads the shell.
host start 9000 &
H=$!
wait_for "$WORK/start.out" "zenithd: started" 15 || fail "run 1 did not start zenithd"
ZD=$(sed -n 's/^zenithd: started, process \([0-9]*\),.*/\1/p' "$WORK/start.out")
wait_for "$WORK/start.out" "^loaded http://127.0.0.1:$PORT/ui/zenith-shell/" 20 ||
  fail "run 1 did not load the shell"
sleep 2
node packages/zenith-ui/build/shot.mjs "http://127.0.0.1:$WEB/" "$SHOT" --size 1440,960 \
  >/dev/null 2>&1 || fail "Broadway's view could not be photographed"
wait "$H" || fail "run 1 ended with an error"
H=""
case $SHOT in "$WORK"/*) KEPT="photographed (scratch, removed at the end)" ;; *) KEPT="shot $SHOT" ;; esac
echo "ok 1: started zenithd (process $ZD) and loaded the shell; $KEPT"

# 2: zenithd answers: the window uses it and starts nothing.
host again 1500 || fail "run 2 ended with an error"
grep -q "zenithd: already running on port $PORT" "$WORK/again.out" || fail "run 2 did not find zenithd"
grep -q "^loaded http://127.0.0.1:$PORT/ui/zenith-shell/" "$WORK/again.out" || fail "run 2 did not load"
echo "ok 2: found zenithd running and loaded the shell"

# 3: another program holds the port: the window says so and starts nothing.
kill "$ZD"
for _ in $(seq 50); do listening "$PORT" || break; sleep 0.1; done
listening "$PORT" && fail "zenithd did not let go of port $PORT"
ZD=""
python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$WORK" >"$WORK/other.log" 2>&1 &
OTHER=$!
for _ in $(seq 50); do listening "$PORT" && break; sleep 0.1; done
set +e
host taken 1500
got=$?
set -e
[ "$got" = 1 ] || fail "run 3 ended with $got, not 1"
grep -q "zenithd: not reachable: Something on port $PORT did not answer as zenithd does" \
  "$WORK/taken.out" || fail "run 3 did not refuse the port"
grep -q "^loaded about:blank" "$WORK/taken.out" || fail "run 3 did not show the trouble page"
echo "ok 3: refused a port another program holds, showed the trouble page, exit 1"

# 4: ZENITH_PORT is not a port: the trouble page, exit 1, nothing started.
set +e
host badport 1500 70000
got=$?
set -e
[ "$got" = 1 ] || fail "run 4 ended with $got, not 1"
grep -q 'zenithd: not reachable: ZENITH_PORT is "70000", not a port' "$WORK/badport.out" ||
  fail "run 4 did not say what was wrong"
grep -q "^loaded about:blank" "$WORK/badport.out" || fail "run 4 did not show the trouble page"
echo "ok 4: a bad ZENITH_PORT showed the trouble page, exit 1"

# 5: zenithd stops while the window is open: the window starts it again on the same port.
PORT5=$(free_port)
host restart 20000 "$PORT5" &
H=$!
wait_for "$WORK/restart.out" "zenithd: started" 15 || fail "run 5 did not start zenithd"
ZD=$(sed -n 's/^zenithd: started, process \([0-9]*\),.*/\1/p' "$WORK/restart.out")
wait_for "$WORK/restart.out" "^loaded http://127.0.0.1:$PORT5/ui/zenith-shell/" 20 ||
  fail "run 5 did not load the shell"
FIRST=$ZD
kill "$ZD"
wait_for "$WORK/restart.out" "zenithd: restarted, process " 15 || fail "run 5 did not restart zenithd"
# The trap stops the restarted zenithd too.
ZD=$(sed -n 's/^zenithd: restarted, process \([0-9]*\),.*/\1/p' "$WORK/restart.out")
[ -n "$ZD" ] && [ "$ZD" != "$FIRST" ] || fail "run 5 did not name a new zenithd"
health=$(curl -s -m 3 -o "$WORK/health.json" -w '%{http_code}' "http://127.0.0.1:$PORT5/api/health") ||
  true
[ "$health" = 200 ] || fail "run 5: /api/health said $health after the restart"
grep -q "\"pid\":$ZD\b" "$WORK/health.json" || fail "run 5: health did not come from process $ZD"
wait "$H" || fail "run 5 ended with an error"
H=""
echo "ok 5: zenithd (process $FIRST) was killed and the window started it again (process $ZD)"
echo "check-broadway: 5 runs fine"
