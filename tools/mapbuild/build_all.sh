#!/usr/bin/env bash
# Rebuild all real-geography maps from the cache populated by fetch.sh.
#   tools/mapbuild/build_all.sh [cache-dir] [out-dir]
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
CACHE=${1:-"$HERE/cache"}
OUT=${2:-"$HERE/../../maps"}
PY="$HERE/.venv/bin/python -I"
$PY "$HERE/build.py" us-states "$CACHE/dl-us/st/cb_2023_us_state_5m.shp" --out "$OUT"
$PY "$HERE/build.py" japan-provinces "$CACHE/dl-jp/kuni.geojson" --out "$OUT"
$PY "$HERE/build.py" gb-historic-counties "$CACHE/dl-gb/hc/Boundary-line-historic-counties_region.shp" --out "$OUT"
$PY "$HERE/build.py" europe-napoleonic "$CACHE/dl-eu/a1/ne_10m_admin_1_states_provinces.shp" --out "$OUT"
