#!/usr/bin/env bash
# Build the static Pyrénées 3D site that Vercel publishes from Git.
#
# Hobby builds are cancelled at 45 minutes. Vercel restores everything under
# .vercel/cache after a successful build, so the toolchain, Cargo artifacts,
# Trunk's wasm-bindgen and wasm-opt binaries, and the GLO-30 GeoTIFF survive
# from one deployment to the next. The first build on a branch is the long one.
#
# The viewer fetches tiles/index.json and tiles/{level}/{x}/{y}.u16 relative to
# the page. Trunk's post_build hook copies data/tiles/maladeta when it can; this
# script copies the same tree into dist/tiles afterwards so the published site
# does not depend on that hook.

set -euo pipefail

# Vercel captures stdout as a pipe, which bash otherwise block-buffers.
if [[ -z "${PYREN3D_LINE_BUFFERED:-}" ]] && command -v stdbuf >/dev/null 2>&1; then
  export PYREN3D_LINE_BUFFERED=1
  exec stdbuf -oL -eL bash "$0" "$@"
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

CACHE="${ROOT}/.vercel/cache"
TRUNK_VERSION="0.22.2"
# Keep this URL in sync with GLO30_URL in crates/pyren3d-dem/src/lib.rs.
DEM_NAME="Copernicus_DSM_COG_10_N42_00_E000_00_DEM"
DEM_URL="https://copernicus-dem-30m.s3.eu-central-1.amazonaws.com/${DEM_NAME}/${DEM_NAME}.tif"
DEM_FILE="${CACHE}/dem/${DEM_NAME}.tif"
TILES="${ROOT}/data/tiles/maladeta"
DIST="${ROOT}/crates/pyren3d-viewer/dist"

export RUSTUP_HOME="${CACHE}/rustup"
export CARGO_HOME="${CACHE}/cargo"
export CARGO_TARGET_DIR="${CACHE}/cargo-target"
export XDG_CACHE_HOME="${CACHE}/xdg"
export CARGO_NET_RETRY=10
export CARGO_REGISTRIES_CRATES_IO_PROTOCOL=sparse
export CARGO_TERM_COLOR="${CARGO_TERM_COLOR:-auto}"
export TRUNK_SKIP_VERSION_CHECK=true

dem_pid=""
SECONDS=0

step() {
  printf '\n==> %s\n' "$*"
}

need_cmd() {
  command -v "$1" >/dev/null 2>&1
}

run_root() {
  if [ "$(id -u)" -eq 0 ]; then
    "$@"
  elif need_cmd sudo; then
    sudo "$@"
  else
    printf 'error: need root to run: %s\n' "$*" >&2
    exit 1
  fi
}

# A Vercel image has no Rust. Ignore a toolchain that happens to be on PATH so
# this script is the same on a developer machine and on the build image.
isolate_path() {
  local entry cleaned=""
  local IFS=':'
  for entry in $PATH; do
    case "$entry" in
      "${CARGO_HOME}/bin" | */cargo/bin | */.cargo/bin | */rustup/bin) continue ;;
    esac
    cleaned="${cleaned:+${cleaned}:}${entry}"
  done
  PATH="${CARGO_HOME}/bin${cleaned:+:${cleaned}}"
  export PATH
  hash -r
}

cleanup() {
  if [[ -n "${dem_pid}" ]] && kill -0 "${dem_pid}" 2>/dev/null; then
    kill "${dem_pid}" 2>/dev/null || true
    wait "${dem_pid}" 2>/dev/null || true
  fi
}
trap cleanup EXIT

ensure_build_tools() {
  if { need_cmd cc || need_cmd gcc; } && need_cmd curl && need_cmd tar; then
    return 0
  fi
  step "Installing a C compiler, curl, and tar"
  if need_cmd dnf; then
    run_root dnf install -y gcc tar curl ca-certificates
  elif need_cmd microdnf; then
    run_root microdnf install -y gcc tar curl ca-certificates
  elif need_cmd yum; then
    run_root yum install -y gcc tar curl ca-certificates
  elif need_cmd apt-get; then
    export DEBIAN_FRONTEND=noninteractive
    run_root apt-get update
    run_root apt-get install -y --no-install-recommends build-essential ca-certificates curl tar
  else
    printf 'error: missing cc/curl/tar and no known package manager\n' >&2
    exit 1
  fi
}

curl_fetch() {
  local url=$1 dest=$2
  local args=(
    --proto '=https'
    --tlsv1.2
    --fail
    --silent
    --show-error
    --location
    --retry 5
    --retry-delay 2
    --max-time 300
    --user-agent "pyren3d-vercel-build/0.1 (Copernicus DEM GLO-30; static site build)"
    --output "$dest"
  )
  if curl --help all 2>/dev/null | grep -q -- '--retry-all-errors'; then
    args+=(--retry-all-errors)
  fi
  curl "${args[@]}" "$url"
}

dem_ok() {
  local size magic
  [[ -f "$DEM_FILE" ]] || return 1
  size=$(wc -c < "$DEM_FILE")
  [[ "$size" -ge 1000000 ]] || return 1
  if need_cmd od; then
    magic=$(od -An -N 4 -t x1 "$DEM_FILE" | tr -d ' \n')
    case "$magic" in
      49492a00 | 4d4d002a) return 0 ;;
      *) return 1 ;;
    esac
  fi
  return 0
}

download_dem() {
  local tmp magic
  if dem_ok; then
    step "Using cached GLO-30 tile ${DEM_FILE}"
    return 0
  fi
  step "Downloading ${DEM_URL}"
  mkdir -p "$(dirname "$DEM_FILE")"
  tmp="${DEM_FILE}.part"
  curl_fetch "$DEM_URL" "$tmp"
  mv "$tmp" "$DEM_FILE"
  if ! dem_ok; then
    rm -f "$DEM_FILE"
    printf 'error: downloaded DEM is not a TIFF larger than 1 MiB\n' >&2
    return 1
  fi
  if need_cmd od; then
    magic=$(od -An -N 4 -t x1 "$DEM_FILE" | tr -d ' \n')
    printf 'GLO-30 tile ready (%s bytes, magic %s)\n' "$(wc -c < "$DEM_FILE")" "$magic"
  fi
}

install_rust() {
  local installer
  mkdir -p "$RUSTUP_HOME" "$CARGO_HOME" "$CARGO_TARGET_DIR"
  if [[ -e "${CARGO_HOME}/bin/rustup" && ! -x "${CARGO_HOME}/bin/rustup" ]]; then
    chmod -R u+x "${CARGO_HOME}/bin"
  fi
  if [[ ! -x "${CARGO_HOME}/bin/rustup" ]]; then
    step "Installing rustup (minimal profile, stable)"
    installer="$(mktemp)"
    curl_fetch "https://sh.rustup.rs" "$installer"
    sh "$installer" -y --profile minimal --default-toolchain stable \
      --target wasm32-unknown-unknown --no-modify-path
    rm -f "$installer"
  else
    step "Using cached rustup at ${CARGO_HOME}"
  fi
  hash -r
  # rust-toolchain.toml also asks for rustfmt and clippy. They are unused here
  # but rustup installs them the first time cargo runs in this repo; the cache
  # keeps them afterwards.
  step "Ensuring the wasm32-unknown-unknown target"
  "${CARGO_HOME}/bin/rustup" target add wasm32-unknown-unknown
  hash -r
  local rustc_path
  rustc_path="$(command -v rustc)"
  if [[ "$rustc_path" != "${CARGO_HOME}/bin/rustc" ]]; then
    printf 'error: rustc resolved to %s, expected %s\n' "$rustc_path" "${CARGO_HOME}/bin/rustc" >&2
    exit 1
  fi
  rustc --version
}

install_trunk() {
  local target dir archive
  case "$(uname -m)" in
    x86_64) target="x86_64-unknown-linux-gnu" ;;
    aarch64 | arm64) target="aarch64-unknown-linux-gnu" ;;
    *)
      printf 'error: unsupported architecture %s\n' "$(uname -m)" >&2
      exit 1
      ;;
  esac
  dir="${CACHE}/trunk-${TRUNK_VERSION}-${target}"
  TRUNK="${dir}/trunk"
  if [[ -e "$TRUNK" && ! -x "$TRUNK" ]]; then
    chmod u+x "$TRUNK"
  fi
  if [[ ! -x "$TRUNK" ]]; then
    step "Downloading Trunk ${TRUNK_VERSION} (${target})"
    mkdir -p "$dir"
    archive="$(mktemp)"
    curl_fetch "https://github.com/trunk-rs/trunk/releases/download/v${TRUNK_VERSION}/trunk-${target}.tar.gz" "$archive"
    tar -xzf "$archive" -C "$dir" trunk
    rm -f "$archive"
    chmod u+x "$TRUNK"
  else
    step "Using cached Trunk ${TRUNK_VERSION}"
  fi
  "$TRUNK" --version
}

generate_tiles() {
  step "Tiling ${DEM_NAME} into ${TILES}"
  # A failed run deletes the cached GeoTIFF. Vercel only stores .vercel/cache
  # after a successful build, and a bad TIFF must not stick around locally either.
  if ! cargo run -p pyren3d-dem --release --locked -- tile \
    --input "$DEM_FILE" \
    --output "$TILES"; then
    rm -f "$DEM_FILE"
    printf 'error: pyren3d-dem failed; removed %s so the next run downloads it again\n' "$DEM_FILE" >&2
    exit 1
  fi
}

build_viewer() {
  local trunk_args=(build --release) help
  help="$("$TRUNK" build --help 2>&1 || true)"
  if [[ "$help" == *"--locked"* ]]; then
    trunk_args+=(--locked)
  fi
  step "trunk ${trunk_args[*]}"
  (
    cd "${ROOT}/crates/pyren3d-viewer"
    "$TRUNK" "${trunk_args[@]}"
  )
  step "Placing the quadtree at ${DIST}/tiles"
  if [[ ! -d "$TILES" ]]; then
    printf 'error: tile output missing at %s\n' "$TILES" >&2
    exit 1
  fi
  rm -rf "${DIST}/tiles"
  mkdir -p "$DIST"
  cp -a "$TILES" "${DIST}/tiles"
  # Trunk leaves an empty lock file next to the site. It is not part of the deploy.
  rm -f "${DIST}/.trunk-lock"
}

verify_dist() {
  local max_level samples expected level side actual_bytes expected_bytes
  local wasm_files js_files tile_files
  shopt -s nullglob
  wasm_files=("${DIST}"/*_bg.wasm)
  js_files=("${DIST}"/*.js)
  shopt -u nullglob

  if [[ ! -f "${DIST}/index.html" ]]; then
    printf 'error: %s is missing\n' "${DIST}/index.html" >&2
    exit 1
  fi
  if [[ ${#wasm_files[@]} -lt 1 || ${#js_files[@]} -lt 1 ]]; then
    printf 'error: dist is missing the wasm module or the js loader\n' >&2
    exit 1
  fi
  if ! grep -F -q -- "$(basename "${wasm_files[0]}")" "${DIST}/index.html"; then
    printf 'error: index.html does not reference %s\n' "${wasm_files[0]}" >&2
    exit 1
  fi
  if ! grep -a -F -q -- "tiles/index.json" "${wasm_files[0]}"; then
    printf 'error: wasm module does not fetch tiles/index.json\n' >&2
    exit 1
  fi
  if [[ ! -f "${DIST}/tiles/index.json" || ! -f "${DIST}/tiles/0/0/0.u16" ]]; then
    printf 'error: dist/tiles is missing index.json or the root tile\n' >&2
    exit 1
  fi

  max_level="$(sed -n 's/^[[:space:]]*"max_level":[[:space:]]*\([0-9][0-9]*\).*/\1/p' "${DIST}/tiles/index.json")"
  samples="$(sed -n 's/^[[:space:]]*"samples":[[:space:]]*\([0-9][0-9]*\).*/\1/p' "${DIST}/tiles/index.json")"
  if [[ -z "$max_level" || -z "$samples" ]]; then
    printf 'error: tiles/index.json has no max_level or samples\n' >&2
    exit 1
  fi

  mapfile -t tile_files < <(find "${DIST}/tiles" -type f -name '*.u16' | sort)
  expected=0
  for ((level = 0; level <= max_level; level++)); do
    side=$((1 << level))
    expected=$((expected + side * side))
  done
  if [[ ${#tile_files[@]} -ne "$expected" ]]; then
    printf 'error: expected %s .u16 tiles through level %s, found %s\n' \
      "$expected" "$max_level" "${#tile_files[@]}" >&2
    exit 1
  fi

  expected_bytes=$((samples * samples * 2))
  for tile in "${tile_files[@]}"; do
    actual_bytes=$(wc -c < "$tile")
    if [[ "$actual_bytes" -ne "$expected_bytes" ]]; then
      printf 'error: %s is %s bytes, expected %s\n' "$tile" "$actual_bytes" "$expected_bytes" >&2
      exit 1
    fi
  done

  printf 'dist ok: index.html, %s, %s tiles of %s bytes\n' \
    "$(basename "${wasm_files[0]}")" "${#tile_files[@]}" "$expected_bytes"
}

main() {
  step "Pyrénées 3D static build (${ROOT})"
  ensure_build_tools
  isolate_path
  mkdir -p "$CACHE"
  download_dem &
  dem_pid=$!
  install_rust
  install_trunk
  if ! wait "$dem_pid"; then
    dem_pid=""
    printf 'error: GLO-30 download failed\n' >&2
    exit 1
  fi
  dem_pid=""
  generate_tiles
  build_viewer
  verify_dist
  step "Cache sizes"
  du -sh \
    "${CACHE}/rustup" \
    "${CACHE}/cargo" \
    "${CACHE}/cargo-target" \
    "${CACHE}/xdg" \
    "${CACHE}/dem" \
    "${CACHE}/trunk-${TRUNK_VERSION}-"* \
    2>/dev/null || true
  printf '\nBuild finished in %ss\n' "$SECONDS"
}

main "$@"
