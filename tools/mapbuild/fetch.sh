#!/usr/bin/env bash
# Download the raw source data for the real-geography maps into a git-ignored cache.
# Each source gets its own directory; nothing in the cache is ever executed.
#   tools/mapbuild/fetch.sh [cache-dir]     (default: tools/mapbuild/cache)
set -euo pipefail
CACHE=${1:-"$(dirname "$0")/cache"}
mkdir -p "$CACHE/dl-us" "$CACHE/dl-gb" "$CACHE/dl-jp" "$CACHE/dl-eu"

# US: Census cartographic boundary file, states, 1:5,000,000 (public domain).
curl -fsSL -o "$CACHE/dl-us/cb_2023_us_state_5m.zip" \
  https://www2.census.gov/geo/tiger/GENZ2023/shp/cb_2023_us_state_5m.zip
unzip -o -q "$CACHE/dl-us/cb_2023_us_state_5m.zip" -d "$CACHE/dl-us/st"

# GB: Ordnance Survey Boundary-Line historic counties (c.1890), OGL v3.
curl -fsSL -o "$CACHE/dl-gb/historic-counties-shp.zip" \
  'https://1897589978-files.gitbook.io/~/files/v0/b/gitbook-x-prod.appspot.com/o/spaces%2FcNpJpLP8RROUaWVQo5ea%2Fuploads%2FzMpbQgTlp6SJqLcEQPGr%2Fboundary-line-historic-counties-shape.zip?alt=media&token=3fabf33b-34a6-45ff-b0d4-da5954451905'
unzip -o -q "$CACHE/dl-gb/historic-counties-shp.zip" -d "$CACHE/dl-gb/hc"

# Japan: Miru Lab ritsuryo province polygons (CC BY-SA 4.0), derived from CODH /
# Honda Kenichi late-Edo village territories and MAFF 2015 settlement boundaries.
curl -fsSL -o "$CACHE/dl-jp/kuni.geojson" https://miru-lab.jp/data/ryoseikoku/kuni.geojson

# Europe: Natural Earth 1:10m admin-1 states and provinces, version 5.1.1 (public domain).
curl -fsSL -o "$CACHE/dl-eu/ne_10m_admin_1_states_provinces.zip" \
  https://naciscdn.org/naturalearth/10m/cultural/ne_10m_admin_1_states_provinces.zip
unzip -o -q "$CACHE/dl-eu/ne_10m_admin_1_states_provinces.zip" -d "$CACHE/dl-eu/a1"

sha256sum "$CACHE"/dl-us/*.zip "$CACHE"/dl-gb/*.zip "$CACHE"/dl-jp/kuni.geojson "$CACHE"/dl-eu/*.zip
