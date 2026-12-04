#!/usr/bin/env bash
# Fetch the IGN MDT05 (5 m, 1.ª cobertura PNOA-LiDAR) for the Maladeta box from
# the public INSPIRE WCS, then (optionally) add it to the tileset as levels 5
# and 6. No CNIG account is needed.
#
#   scripts/fetch-mdt05.sh              fetch the strips into data/cache/mdt05
#   scripts/fetch-mdt05.sh --tile       fetch, then run `pyren3d-dem detail`
#
# The WCS rejects a raster wider or taller than 4096 px, so the box is cut into
# overlapping strips (`pyren3d-dem wcs-plan` lists them). Requests are snapped
# to the native MDT05 grid (1/22 200°) so neighbouring strips share pixel
# edges and `pyren3d-dem detail` can join them. Levels 0 to 4 must already
# exist: run `pyren3d-dem tile` first.
#
# Not used by scripts/vercel-build.sh.
#
# Source:  https://servicios.idee.es/wcs-inspire/mdt  CoverageId=Elevacion4258_5
# Licence: Orden FOM/2807/2015, compatible with CC-BY 4.0, attribution required:
#   Obra derivada de MDT05 (1.ª cobertura PNOA-LiDAR) © Instituto Geográfico Nacional / CNIG.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

OUT="${MDT05_DIR:-data/cache/mdt05}"
TILES="${TILES_DIR:-data/tiles/maladeta}"
TILE=0
BOX=()

while [[ $# -gt 0 ]]; do
  case "$1" in
    --tile) TILE=1 ;;
    --west | --south | --east | --north)
      BOX+=("$1" "${2:?$1 needs a value}")
      shift
      ;;
    -h | --help)
      sed -n '2,20p' "$0"
      exit 0
      ;;
    *)
      printf 'error: unknown argument %s\n' "$1" >&2
      exit 2
      ;;
  esac
  shift
done

cli() {
  cargo run --quiet --release --locked -p pyren3d-dem -- "$@"
}

mkdir -p "$OUT"
strips=()
# Each line is "<file name><TAB><url>".
while IFS=$'\t' read -r name url; do
  [[ -n "$name" ]] || continue
  dest="${OUT}/${name}"
  strips+=("$dest")
  if [[ -s "$dest" ]] && [[ "$(od -An -N 4 -t x1 "$dest" | tr -d ' \n')" == "49492a00" ]]; then
    printf 'using cached %s\n' "$dest"
    continue
  fi
  printf 'fetching %s\n' "$name"
  curl --proto '=https' --tlsv1.2 --fail --silent --show-error --location \
    --retry 5 --retry-delay 3 --max-time 600 \
    --user-agent "pyren3d-fetch-mdt05/0.1 (terrain tiling)" \
    --output "${dest}.part" "$url"
  # A WCS error comes back as XML with a 200 status: keep only a TIFF.
  if [[ "$(od -An -N 4 -t x1 "${dest}.part" | tr -d ' \n')" != "49492a00" ]]; then
    printf 'error: %s is not a little-endian GeoTIFF; the service said:\n' "$name" >&2
    head -c 600 "${dest}.part" >&2
    rm -f "${dest}.part"
    exit 1
  fi
  mv "${dest}.part" "$dest"
done < <(cli wcs-plan ${BOX[@]+"${BOX[@]}"})

if [[ ${#strips[@]} -eq 0 ]]; then
  printf 'error: wcs-plan listed no strip\n' >&2
  exit 1
fi
printf '%s strip(s) in %s\n' "${#strips[@]}" "$OUT"

if [[ "$TILE" -eq 1 ]]; then
  args=(detail --tiles "$TILES")
  for strip in "${strips[@]}"; do
    args+=(--mdt05 "$strip")
  done
  cli "${args[@]}"
else
  printf 'next: cargo run --release -p pyren3d-dem -- detail --tiles %s' "$TILES"
  printf ' --mdt05 %s' "${strips[@]}"
  printf '\n'
fi
