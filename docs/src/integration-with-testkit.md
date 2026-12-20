# Integration with soroban-testkit

`soroban-bench` and `soroban-testkit` work hand-in-hand:

1. **Benchmark to Property Test**: Export macro-scenarios directly into `soroban-testkit` property tests:
   ```bash
   soroban-bench export-testkit scenario.toml --output tests/benchmark_invariant.rs
   ```
2. **Budget Diff Verification**: Testkit assertions verify CPU instruction and memory limits derived from bench profiles:
   ```rust
   soroban_testkit::budget::assert_cpu_instructions_under(&env, 1_500_000);
   ```
3. **Continuous Performance Baselines**: Catch silent resource regressions before PR merge.

## Step-by-Step: Ingesting Budget Snapshots in CI

1. **Generate a baseline snapshot locally** from your `soroban-testkit` suite and commit it alongside your contract (for example, `benchmarks/baseline.json`).
2. **Capture a PR snapshot in CI** after running your testkit budget checks:
   ```bash
   cargo test --release -- --nocapture
   ```
3. **Export or compare scenarios with `soroban-bench`** against the committed baseline:
   ```bash
   soroban-bench export-testkit scenario.toml --output tests/benchmark_invariant.rs
   ```
4. **Enforce upper bounds in your tests** so CI fails fast when CPU instructions or memory exceed budget:
   ```rust
   soroban_testkit::budget::assert_cpu_instructions_under(&env, 1_500_000);
   ```
5. **Update the baseline intentionally** whenever a deliberate optimization or feature change shifts the expected footprint, documenting the delta in the PR description.
