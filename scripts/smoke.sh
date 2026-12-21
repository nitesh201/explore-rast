#!/usr/bin/env bash
# Browser smoke test: build, serve dist/, load the app in headless Chrome with WebGPU,
# fail on any startup or GPU/WGSL error, and save one screenshot per case.
# Needs Python 3, curl, Node 22+ (no packages), and Chrome.
#
#   scripts/smoke.sh [--no-build] [--dist DIR] [--out DIR] [name=query ...]
#
# Each case is a name and a URL query (see "Configure a run" in README.md), e.g.
#   scripts/smoke.sh edges='view=edges&seed=3'
# With no cases, a default set covering every mode and debug view runs.
# CHROME overrides the browser binary (default: Google Chrome on macOS).
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
chrome=${CHROME:-"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"}
dist=$root/dist
out=$root/target/smoke
build=1
cases=()
while (($#)); do
    case $1 in
        --no-build) build=0 ;;
        --dist) dist=$2; shift ;;
        --out) out=$2; shift ;;
        *=*) cases+=("$1") ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
    shift
done
if ((${#cases[@]} == 0)); then
    # Keep in sync with the query parameters in src/config.rs.
    cases=(
        default= walk=mode=walk edges=view=edges depth=view=depth normals=view=normals
        styled='width=3&calligraphy=0.8&dash=12,6&wobble=2'
        gallery='stage=gallery'
        gallery-styled='stage=gallery&width=3&calligraphy=0.7&wobble=1.5'
        terrain='stage=terrain' city='stage=city&seed=3' forest='stage=forest'
        forest-styled='stage=forest&width=3&calligraphy=0.7&wobble=1.5'
    )
fi

if ((build)); then
    (cd "$root" && trunk build)
fi
[[ -f $dist/index.html ]] || { echo "no build in $dist" >&2; exit 1; }
[[ -x $chrome ]] || { echo "Chrome not found at $chrome; set CHROME" >&2; exit 1; }
mkdir -p "$out"

port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$dist" >/dev/null 2>&1 &
server=$!
trap 'kill $server 2>/dev/null; wait $server 2>/dev/null || true' EXIT
for _ in $(seq 50); do
    curl -sf "http://127.0.0.1:$port/" >/dev/null && break
    sleep 0.1
done

node "$root/scripts/smoke.mjs" "$chrome" "http://127.0.0.1:$port" "$out" "${cases[@]}"
