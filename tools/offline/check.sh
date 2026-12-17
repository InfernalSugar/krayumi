#!/usr/bin/env bash
# The offline promise (S15-T19): a project worked on alone never goes online.
#
# Runs the native app's solo-session test (shell::offline_tests) under strace and fails on
# any connection to a network address: anything but this machine's own (loopback) and
# local sockets, and any name lookup (port 53) at all. Linux, with strace.
#
#   tools/offline/check.sh            (builds the test program first)
set -euo pipefail
cd "$(dirname "$0")/../.."
command -v strace >/dev/null || { echo "needs strace"; exit 2; }
test_bin=$(cargo test -p krayumi-native --lib --no-run --message-format=json 2>/dev/null \
  | python3 -c '
import sys, json
for line in sys.stdin:
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if m.get("reason") == "compiler-artifact" and m.get("profile", {}).get("test") \
       and m.get("target", {}).get("name") == "krayumi_native" and m.get("executable"):
        print(m["executable"])
' | tail -1)
[ -n "$test_bin" ] || { echo "the test program wasn't found"; exit 2; }
trace=$(mktemp)
strace -f -qq -e trace=connect,sendto,sendmsg -o "$trace" \
  "$test_bin" shell::offline_tests::a_solo_session_never_goes_online --exact --test-threads=1
# (a network address that isn't loopback, or a name lookup)
bad=$(grep -E 'sa_family=AF_INET6?' "$trace" \
  | grep -vE 'inet_addr\("127\.|inet_pton\(AF_INET6, "::1"' || true)
dns=$(grep -E 'sin6?_port=htons\(53\)' "$trace" || true)
echo "connections seen: $(grep -c 'connect(' "$trace" || true) (all kinds)"
if [ -n "$bad$dns" ]; then
  echo "The solo session went online:"
  printf '%s\n%s\n' "$bad" "$dns" | grep -v '^$' | head -20
  exit 1
fi
echo "No network connections: the solo session stayed offline."
