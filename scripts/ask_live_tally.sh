# Runs each Ask live probe N times on the owner's provider and prints pass counts. Usage: bash scripts/ask_live_tally.sh 5 (TESTS="open read" to pick).
cd "$(dirname "$0")/../src"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-target}
for t in ${TESTS:-open follow_up switch mixed check read jobs plan}; do
  ok=0
  for i in $(seq 1 $1); do
    sleep 6; timeout 200 cargo test -q -p teko --bin teko "ask_live_$t" -- --ignored --exact "guide::tests::ask_live_$t" > /tmp/tally_out.txt 2>&1
    if grep -q "test result: ok. 1 passed" /tmp/tally_out.txt; then ok=$((ok+1)); else grep -E "panicked|^thread|assert|left|right|AI answered" /tmp/tally_out.txt | head -3 | sed "s/^/   [$t] /"; fi
  done
  echo "$t: $ok/$1"
done
