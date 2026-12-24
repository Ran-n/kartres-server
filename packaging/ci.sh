#!/usr/bin/env bash
# ------------------------------------------------------------------------------
#+ Authors: 	Ran# <ran.hash@proton.me>
#+ Created: 	2026/12/23 15:20:02.278447
#+ Revised: 	2026/12/24 03:21:19.242464
# ------------------------------------------------------------------------------


# Every check CI runs, runnable on this PC: `bash packaging/ci.sh` runs the Rust checks; name one part to run
# only it: rust, coverage, scripts, build.
#
#   rust      format, lint, tests and cargo audit; needs KARTRES_SERVER_TEST_DATABASE_URL (CONTRIBUTING.md)
#   coverage  the same tests under cargo-llvm-cov with the line gate; needs that variable too
#   scripts   the deployment scripts and units; Linux only, with shellcheck, minisign, b3sum and systemd
#   build     a static binary for this Linux machine's architecture, with musl-gcc, into dist/
set -euo pipefail
cd "$(dirname "$0")/.."

rust() {
  cargo fmt --all -- --check
  cargo clippy --locked --workspace --all-targets -- -D warnings
  cargo test --locked --workspace
  cargo audit  # known vulnerabilities in Cargo.lock; cargo install cargo-audit --version 0.22.2 --locked
}

coverage() {
  cargo coverage
}

scripts() {
  shellcheck -s sh packaging/linux/*.sh
  shellcheck packaging/ci.sh
  units
  sh packaging/linux/test-deploy.sh
}

# systemd-analyze checks that what a unit names exists, so stand-ins are installed on the runner.
units() {
  id kartres_server >/dev/null 2>&1 || sudo useradd --system --no-create-home kartres_server
  sudo install -d /opt/kartres-server/current /etc/kartres-server
  sudo install -m 0755 /bin/true /opt/kartres-server/current/kartres-server
  sudo install -m 0755 packaging/linux/backup.sh /opt/kartres-server/backup.sh
  sudo touch /etc/kartres-server/env
  systemd-analyze verify packaging/linux/kartres-server.service \
    packaging/linux/kartres-server-backup.service packaging/linux/kartres-server-backup.timer
}

build() {
  local arch version asset
  arch=$(uname -m)
  version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
  asset="kartres-server-$version-linux-$arch-portable"
  rustup target add "$arch-unknown-linux-musl"
  cargo build --locked --release --target "$arch-unknown-linux-musl" --bin kartres-server
  mkdir -p dist
  cp "target/$arch-unknown-linux-musl/release/kartres-server" "dist/$asset"
  [ "$("dist/$asset" --version)" = "kartres-server $version" ]
  if [[ $(ldd "dist/$asset" 2>&1) == *"=>"* ]]; then
    echo "ci.sh: dist/$asset is not static" >&2
    exit 1
  fi
  (cd dist && b3sum "$asset" >"$asset.b3" && b3sum --check "$asset.b3")
}

case "${1:-rust}" in
  rust) rust ;;
  coverage) coverage ;;
  scripts) scripts ;;
  build) build ;;
  *) echo "unknown part: $1 (rust, coverage, scripts, build)" >&2; exit 2 ;;
esac
