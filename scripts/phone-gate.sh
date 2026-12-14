#!/bin/sh
# The gate for "ADB over the internet": a real adbd, a real `adb` client, the real tunnel.
#
# It runs only on a phone you name, and refuses anything else:
#   ANDROID_SERIAL   the adb transport of the test phone (USB serial, or ip:port of wireless debugging)
#   EXPECT_SERIAL    its `ro.serialno`, checked before anything else is done
# The model must start with NX (the test phone). The owner's personal phone is never a target.
#
# It does not change the phone: the phone's own adbd port is reached with `adb forward`, which for a
# wireless transport is the port wireless debugging already listens on (`ADBD_PORT`, default: ask the
# phone), and for USB is 5555 only if you have already run `adb tcpip 5555` yourself.
#
# Roles, both on this computer, with two separate identities:
#   device role   `athena serve --adb 127.0.0.1:$FWD`
#   caller role   `athena connect`, then a real `adb connect` to the local port it prints
#
# This proves the tunnel against a real adbd. It does not prove the Android host (none exists yet)
# nor two different networks: the "internet" here is one machine.
set -eu

ATHENA=${ATHENA:-target/debug/athena}
FWD=${FWD:-15555}
: "${ANDROID_SERIAL:?set ANDROID_SERIAL to the test phone's adb transport}"
: "${EXPECT_SERIAL:?set EXPECT_SERIAL to the test phone's ro.serialno}"
# A wireless-debugging port is taken from the transport (ip:port) unless given.
ADBD_PORT=${ADBD_PORT:-${ANDROID_SERIAL##*:}}
export ANDROID_SERIAL ADB_MDNS_AUTO_CONNECT=0

WORK=$(mktemp -d)
PIDS=""
LINE=""
cleanup() {
    for pid in $PIDS; do kill "$pid" 2>/dev/null || true; done
    [ -n "$LINE" ] && adb disconnect "$LINE" >/dev/null 2>&1 || true
    adb forward --remove "tcp:$FWD" >/dev/null 2>&1 || true
    rm -rf "$WORK"
}
trap cleanup EXIT INT TERM
fail() { echo "GATE FAILED: $*" >&2; exit 1; }

[ -x "$ATHENA" ] || fail "build athena first: cargo build -p athena-app"
MODEL=$(adb shell getprop ro.product.model | tr -d '\r')
case "$MODEL" in NX*) ;; *) fail "the model is not an NX; refusing to touch this phone" ;; esac
[ "$(adb shell getprop ro.serialno | tr -d '\r')" = "$EXPECT_SERIAL" ] || fail "ro.serialno is not the expected one"

adb forward "tcp:$FWD" "tcp:$ADBD_PORT" >/dev/null

CALLER_HOME="$WORK/caller"; DEVICE_HOME="$WORK/device"
CALLER_ID=$(ATHENA_HOME="$CALLER_HOME" "$ATHENA" id)
DEVICE_ID=$(ATHENA_HOME="$DEVICE_HOME" "$ATHENA" id)
ATHENA_HOME="$DEVICE_HOME" "$ATHENA" grant "$CALLER_ID" --for 1h >/dev/null

ATHENA_HOME="$DEVICE_HOME" "$ATHENA" serve --adb "127.0.0.1:$FWD" >"$WORK/serve.log" 2>&1 &
SERVE=$!; PIDS="$PIDS $SERVE"
for _ in $(seq 1 50); do grep -q '^address ' "$WORK/serve.log" 2>/dev/null && break; sleep 0.2; done
ADDR=$(sed -n 's/^address  //p' "$WORK/serve.log")
[ -n "$ADDR" ] || fail "the device role did not start"

ATHENA_HOME="$CALLER_HOME" "$ATHENA" connect "$DEVICE_ID" --addr "$ADDR" >"$WORK/connect.log" 2>&1 &
CONNECT=$!; PIDS="$PIDS $CONNECT"
for _ in $(seq 1 100); do grep -q '^adb connect ' "$WORK/connect.log" 2>/dev/null && break; sleep 0.2; done
LINE=$(sed -n 's/^adb connect //p' "$WORK/connect.log")
[ -n "$LINE" ] || fail "connect did not open a port"

# From here the tunnel's transport is the only one addressed.
unset ANDROID_SERIAL
adb connect "$LINE" | grep -q 'connected' || fail "adb connect did not connect to the tunnel"
OUT=$(timeout 20 adb -s "$LINE" shell 'echo athena-ok') || fail "no shell through the tunnel"
[ "$OUT" = athena-ok ] || fail "unexpected shell answer"
[ "$(adb -s "$LINE" shell getprop ro.serialno | tr -d '\r')" = "$EXPECT_SERIAL" ] || fail "the tunnel reached a different phone"
echo "PASS: real adb -> tunnel -> real adbd on $MODEL"

ATHENA_HOME="$DEVICE_HOME" "$ATHENA" revoke "$CALLER_ID" >/dev/null
kill -HUP "$SERVE"
sleep 2
if timeout 8 adb -s "$LINE" shell echo still-here >/dev/null 2>&1; then
    fail "the shell still worked after the grant was revoked"
fi
echo "PASS: revoked grant cut the live adb session"

PORT=${LINE##*:}
kill -INT "$CONNECT"; wait "$CONNECT" 2>/dev/null || true
sleep 1
if python3 -c "import socket,sys; s=socket.socket(); s.settimeout(1); sys.exit(0 if s.connect_ex(('127.0.0.1',$PORT))==0 else 1)"; then
    fail "the local port $PORT still accepts connections after stop"
fi
echo "PASS: local port freed after stop"
