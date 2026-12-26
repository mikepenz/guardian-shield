#!/bin/zsh
# Runs the benchmarks of every crate that has some and prints their tables.
# Usage: scripts/bench.sh [--save NAME] [--compare NAME] [--quick] [filter...]
#   --save NAME     keeps the numbers, in target/bench, under that name.
#   --compare NAME  runs again and shows the difference to a saved run. Allocations are exact, so a change in them is
#                   real. Time depends on what else the machine does: run when it is quiet, and repeat before believing it.
#   --quick         a shorter run for a first look.
#   filter          only the cases that have this text in their name.
# Also: --fail-above PERCENT ends with 1 if a case is slower or allocates more than that.
# The questions of the app's windows are timed on a large database, apart from this:
#   cargo test -p guardiand --release timings -- --ignored --nocapture   (BUSY=1 adds downloads arriving meanwhile)
# The memory report of the proxy is separate: cargo bench -p guardian-proxy --bench memory [-- --quick]
set -e
cd "${0:h}/.."
benches=(
  guardian-secrets:secrets
  guardian-commit:commit
  guardian-core:core
  guardian-registry:registry
  guardian-proxy:proxy
  guardian-posture:posture
)
for entry in $benches; do
  cargo bench -p ${entry%%:*} --bench ${entry##*:} -- "$@"
done
