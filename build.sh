#!/usr/bin/env bash
set -euo pipefail

usage() {
    printf 'Usage: ./build.sh\n\nBuilds the optimized desktop command line; does not install, sign, publish or deploy.\n'
}
if [[ $# -gt 0 ]]; then
    case "$1" in -h|--help) usage; exit 0 ;; *) usage >&2; exit 2 ;; esac
fi

root="$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd -- "$root"
exec cargo xtask build
