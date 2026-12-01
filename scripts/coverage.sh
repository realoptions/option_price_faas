#!/usr/bin/env bash
#
# Run the test suite with LLVM coverage instrumentation and write an lcov report.
#
# Replaces the old `-Zprofile` + grcov recipe.  `-Zprofile` no longer exists in
# rustc ("error: unknown unstable option: `profile`"), so that leg of the build
# job could not run at all on a current nightly.  `-Cinstrument-coverage` is the
# supported replacement and, unlike the pinned x86_64 grcov release binary, it
# works on any host architecture and needs no network download.
#
# Usage: scripts/coverage.sh [crate name]
#
# Writes target/coverage/lcov.info by default (what the codecov upload step reads)
# and prints a per file summary.  Override the destination with COVERAGE_OUTPUT and
# the scratch directory with COVERAGE_WORK_DIR.
#
# Exits non zero when no coverage data is produced, so a job that silently measured
# nothing fails instead of reporting 0%.

set -euo pipefail

CRATE_NAME="${1:-$(sed -n 's/^name *= *"\([^"]*\)".*/\1/p' Cargo.toml | head -1)}"
OUT="${COVERAGE_OUTPUT:-target/coverage/lcov.info}"
WORK_DIR="${COVERAGE_WORK_DIR:-target/coverage}"

sysroot="$(rustc --print sysroot)"
host="$(rustc -vV | sed -n 's/^host: //p')"
llvm_bin="${sysroot}/lib/rustlib/${host}/bin"
profdata="${llvm_bin}/llvm-profdata"
cov="${llvm_bin}/llvm-cov"

# Fall back to a system wide install if the rustup llvm-tools component is absent.
if [[ ! -x "${profdata}" ]]; then profdata="$(command -v llvm-profdata || true)"; fi
if [[ ! -x "${cov}" ]]; then cov="$(command -v llvm-cov || true)"; fi

if [[ -z "${profdata:-}" || ! -x "${profdata}" || -z "${cov:-}" || ! -x "${cov}" ]]; then
  echo "error: llvm-profdata / llvm-cov not found in ${llvm_bin}" >&2
  echo "hint: rustup component add llvm-tools-preview" >&2
  exit 1
fi

rm -rf "${WORK_DIR}"
mkdir -p "${WORK_DIR}"

# Both the test run and the --no-run query below have to see the same RUSTFLAGS,
# otherwise cargo rebuilds the test binaries without coverage mapping and the
# report comes out empty.
export RUSTFLAGS="${RUSTFLAGS:-} -Cinstrument-coverage"
export LLVM_PROFILE_FILE="${WORK_DIR}/%p-%m.profraw"

echo "== running tests with -Cinstrument-coverage =="
cargo test --verbose --workspace

profraw=()
while IFS= read -r -d '' f; do profraw+=("${f}"); done \
  < <(find "${WORK_DIR}" -name '*.profraw' -print0)
if [[ ${#profraw[@]} -eq 0 ]]; then
  echo "error: no .profraw files were written to ${WORK_DIR}" >&2
  exit 1
fi

"${profdata}" merge -sparse "${profraw[@]}" -o "${WORK_DIR}/merged.profdata"

# Ask cargo which test executables exist instead of guessing paths inside the
# target directory; the unit test, integration test and doc test binaries are all
# reported there.
binaries=()
while IFS= read -r exe; do
  [[ -n "${exe}" && -x "${exe}" ]] && binaries+=("${exe}")
done < <(cargo test --workspace --no-run --message-format=json 2>/dev/null \
  | sed -n 's/.*"executable"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')
if [[ ${#binaries[@]} -eq 0 ]]; then
  echo "error: cargo reported no test executables to read coverage from" >&2
  exit 1
fi

ignore='(\.cargo/registry|\.rustup|rustc/|/target/)'

echo "== writing ${OUT} =="
"${cov}" export --format=lcov \
  --instr-profile="${WORK_DIR}/merged.profdata" \
  --ignore-filename-regex="${ignore}" \
  "${binaries[@]}" > "${OUT}"

"${cov}" report --instr-profile="${WORK_DIR}/merged.profdata" \
  --ignore-filename-regex="${ignore}" "${binaries[@]}"
