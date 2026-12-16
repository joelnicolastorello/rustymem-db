#!/bin/sh
# verify: the single quality gate of the project.
#
# Runs every gate in order and ends with a one-line summary. Each gate ends passed, failed or
# skipped (a tool or resource is missing); a skipped gate is not a passed gate.
#
# Exits 1 when any gate failed, 2 when none failed but some were skipped, 0 only when all ran and
# passed. Usage: sh scripts/verify.sh

cd "$(dirname "$0")/.." || exit 1

passed=0
failed=0
skipped=0
failed_names=""
skipped_names=""

# Runs a gate. First argument: the announced name. The rest: the command.
gate() {
    name="$1"
    shift
    echo "gate: $name"
    if "$@"; then
        passed=$((passed + 1))
        echo "passed: $name"
    else
        failed=$((failed + 1))
        failed_names="$failed_names $name;"
        echo "failed: $name"
    fi
}

# Records a gate that could not run. Arguments: name and reason.
skip() {
    skipped=$((skipped + 1))
    skipped_names="$skipped_names $1 ($2);"
    echo "skipped: $1 ($2)"
}

# Whether cargo has a subcommand installed. Argument: the subcommand.
has_cargo() {
    cargo "$1" --version >/dev/null 2>&1
}

# Project gates.
gate "format" cargo fmt --all --check
gate "lint" cargo clippy --workspace --all-targets --all-features -- -D warnings
gate "architecture" cargo test -p architecture-tests
gate "tests" cargo test --workspace
gate "plugin shim syntax" sh -n plugin/bin/rustymem

if has_cargo deny; then
    gate "dependencies: deny" cargo deny check
else
    skip "dependencies: deny" "cargo-deny missing"
fi

if has_cargo audit; then
    gate "dependencies: audit" cargo audit
else
    skip "dependencies: audit" "cargo-audit missing"
fi

if has_cargo machete; then
    gate "unused dependencies" cargo machete
else
    skip "unused dependencies" "cargo-machete missing"
fi

gate "documentation" env RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps

echo "verify: $passed passed, $failed failed, $skipped skipped"
if [ -n "$failed_names" ]; then
    echo "failed:$failed_names"
fi
if [ -n "$skipped_names" ]; then
    echo "skipped:$skipped_names"
fi

if [ "$failed" -gt 0 ]; then
    exit 1
fi
if [ "$skipped" -gt 0 ]; then
    exit 2
fi
exit 0
