#!/bin/sh
# Checks a commit of the GitHub repository on this Mac: what ci.yml does on Windows and
# Linux, because GitHub's own Macs are too busy to wait for them with every pull request.
#
# Usage: check-on-mac.sh <commit or branch>
#
# Everything goes into ~/.cache/floret-ci, also a Rust of its own, so nothing that is
# installed on this Mac makes a difference or is changed. The folder can be deleted at any
# time; then the next run takes longer. The last line says "ALL OK" or "NOT OK".

if [ $# -ne 1 ]; then
    echo "usage: $0 <commit or branch>" >&2
    exit 2
fi
# A Mac that falls asleep would take until somebody comes back to it.
if [ -z "${FLORET_CI_AWAKE:-}" ]; then
    FLORET_CI_AWAKE=1 exec caffeinate -i sh "$0" "$@"
fi

base=$HOME/.cache/floret-ci
export RUSTUP_HOME="$base/rustup" CARGO_HOME="$base/cargo" CARGO_TARGET_DIR="$base/target"
export CARGO_BUILD_WARNINGS=deny CARGO_INCREMENTAL=0 CARGO_TERM_COLOR=never
export PATH="$CARGO_HOME/bin:$PATH"
mkdir -p "$base" || exit 1

if ! mkdir "$base/lock" 2>/dev/null; then
    echo "Another check is running. If not, delete $base/lock." >&2
    exit 1
fi
trap 'rmdir "$base/lock"' EXIT
trap 'exit 1' INT TERM

if [ ! -x "$CARGO_HOME/bin/rustup" ]; then
    url=https://static.rust-lang.org/rustup/dist/aarch64-apple-darwin/rustup-init
    curl --proto '=https' --tlsv1.2 -sSf "$url" -o "$base/rustup-init" || exit 1
    chmod +x "$base/rustup-init"
    # It would complain about the Rust of this Mac.
    RUSTUP_INIT_SKIP_PATH_CHECK=yes \
        "$base/rustup-init" -y -q --no-modify-path --default-toolchain none || exit 1
fi

if [ ! -d "$base/repo/.git" ]; then
    git clone -q https://github.com/hulyhulyhuly/floret.git "$base/repo" || exit 1
fi
cd "$base/repo" || exit 1
git fetch -q -p origin || exit 1
commit=$(git rev-parse -q --verify "origin/$1^{commit}" || git rev-parse -q --verify "$1^{commit}")
if [ -z "$commit" ]; then
    echo "GitHub has no commit or branch $1" >&2
    exit 1
fi
git checkout -q --force --detach "$commit" && git clean -q -fd || exit 1
# The version is in rust-toolchain.toml.
rustup toolchain install >"$base/toolchain.log" 2>&1 || { cat "$base/toolchain.log"; exit 1; }

echo "commit $(git log -1 --format='%H %s')"
echo "macOS $(sw_vers -productVersion) $(uname -m), $(rustc --version)"

result="ALL OK"
check() { # check <name> <command...>
    name=$1
    shift
    start=$(date +%s)
    nice -n 10 "$@" >"$base/$name.log" 2>&1
    code=$?
    echo "$name: exit $code after $(($(date +%s) - start)) s"
    if [ $code -ne 0 ]; then
        result="NOT OK, see $base/$name.log"
        grep -nE '^(error|warning)|panicked|FAILED|^ +--> ' "$base/$name.log" | head -60
    fi
}
check clippy cargo clippy --workspace --all-targets --locked --keep-going
check test cargo test --workspace --locked --no-fail-fast
sed -n 's/^test result: .* \([0-9]*\) passed; \([0-9]*\) failed;.*/\1 \2/p' "$base/test.log" |
    awk '{ passed += $1; failed += $2 } END { print "tests: " passed " passed, " failed " failed" }'
check release cargo build --release --locked -p floret-app --bin floret -p floret-cli --bin floret-cli

echo "$result"
[ "$result" = "ALL OK" ]
