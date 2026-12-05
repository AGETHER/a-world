#!/usr/bin/env bash
# Enforces crate rules from ARCHITECTURE §3 and PROJECT_RULES §4:
#   1. aworld-core and aworld-realm have no I/O dependencies.
#   2. Internal dependency directions: core <- realm <- mind <- runtime;
#      server depends on core + realm only (it never runs LLMs, ROADMAP D1).
set -euo pipefail

deps_of() {
  cargo tree -p "$1" -e normal --prefix none --format '{p}' | awk '{print $1}' | sort -u
}

status=0
io_crates='^(tokio|async-std|smol|mio|reqwest|hyper|axum|tower|tungstenite|tokio-tungstenite|sqlx|rusqlite|keyring|tauri)$'

for crate in aworld-core aworld-realm; do
  bad=$(deps_of "$crate" | grep -E "$io_crates" || true)
  if [ -n "$bad" ]; then
    echo "error: $crate must stay free of I/O, but depends on: $(echo "$bad" | tr '\n' ' ')"
    status=1
  else
    echo "ok: $crate has no I/O dependencies"
  fi
done

forbid() { # forbid <crate> <dependency...>
  local crate=$1; shift
  local deps; deps=$(deps_of "$crate")
  for dep in "$@"; do
    if echo "$deps" | grep -qx "$dep"; then
      echo "error: $crate must not depend on $dep"
      status=1
    fi
  done
}

forbid aworld-core    aworld-realm aworld-mind aworld-runtime aworld-server
forbid aworld-realm   aworld-mind aworld-runtime aworld-server
forbid aworld-mind    aworld-runtime aworld-server
forbid aworld-runtime aworld-server
forbid aworld-server  aworld-mind aworld-runtime

[ "$status" -eq 0 ] && echo "ok: internal dependency directions"
exit "$status"
