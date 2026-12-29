# Integration with `soroban-testkit`

`soroban-bench` and `soroban-testkit` share the same canonical `budget.json` (`version: 1`) schema and form a bidirectional verification loop:

1. **Ingest Real `soroban-testkit` `budget.json` Snapshots**:
   Pass any `BudgetBaseline` (`budget.json`) or `BudgetSnapshot` JSON exported by `soroban-testkit-core` directly into `soroban-bench run` or `soroban-bench diff`:
   ```bash
   soroban-bench run examples/scenarios/liquidity_pool.toml \
     --metrics examples/testkit_amm_budget.json

   soroban-bench diff \
     --baseline examples/testkit_amm_budget.json \
     --current target/pr_budget.json \
     --per-step \
     --threshold 5.0 \
     --format markdown
   ```
2. **Export Scenario Metrics Back to `soroban-testkit` `budget.json`**:
   ```bash
   soroban-bench run examples/scenarios/liquidity_pool.toml \
     --export-testkit-baseline benchmarks/budget.json
   ```
3. **Generate `soroban-testkit-core` `BudgetGuard` Tests**:
   ```bash
   soroban-bench export-testkit examples/scenarios/liquidity_pool.toml \
     --output tests/benchmark_invariant.rs
   ```
   The generated test enforces your CPU and memory ceilings directly using `soroban-testkit-core`'s `BudgetGuard` and `BudgetSnapshot`:
   ```rust
   use soroban_sdk::Env;
   use soroban_testkit_core::budget::{BudgetGuard, BudgetSnapshot};

   #[test]
   fn test_swap_within_budget() {
       let env = Env::default();
       let guard = BudgetGuard::new("swap")
           .cpu_ceiling(1_500_000)
           .mem_ceiling(100_000);
       let snapshot = BudgetSnapshot::capture(&env.cost_estimate().budget());
       guard.assert_within(&snapshot);
   }
   ```

## Step-by-Step: Gating Pull Requests with `budget.json` in CI

1. **Record a baseline** using `soroban-testkit-core::budget::BudgetBaseline` (commit `budget.json` alongside your contract).
2. **Measure PR costs in CI** by running your `soroban-testkit` suite to emit `pr_budget.json`.
3. **Gate regressions per-step** with `soroban-bench diff --per-step`:
   ```bash
   soroban-bench diff \
     --baseline budget.json \
     --current pr_budget.json \
     --per-step \
     --threshold 5.0 \
     --format markdown > diff_comment.md
   ```
4. **Generate a visual HTML diff artifact** for reviewers:
   ```bash
   soroban-bench diff \
     --baseline budget.json \
     --current pr_budget.json \
     --per-step \
     --format html > diff_dashboard.html
   ```
5. **Update the baseline intentionally** whenever a deliberate optimization or protocol feature shifts resource budgets, recording the commit in `.benchmarks/history.json` via `--record`.
