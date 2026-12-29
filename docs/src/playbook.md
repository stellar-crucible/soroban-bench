# Real-World AMM & Escrow Benchmarking Playbook

This playbook walks through a production Soroban performance workflow combining `soroban-testkit` budget snapshots, `soroban-bench` WASM inspection, per-step regression diffing, and Protocol 23 rent optimization.

## 1. Scaffold Benchmarks for Your Contract

```bash
soroban-bench init --template amm --dir benchmarks
soroban-bench validate benchmarks/scenario.toml
```

## 2. Gate Compiled WASM Size Against the 64 KiB Mainnet Cap

Before deploying or merging a refactor, inspect the compiled `.wasm` artifact and diff it against `main`:

```bash
# Single artifact report (fails CI if > 65,536 bytes)
soroban-bench wasm target/wasm32-unknown-unknown/release/pool.wasm --protocol 23

# Compare main vs PR build section-by-section (fail if growth > 2 KiB)
soroban-bench wasm-diff \
  --baseline main_pool.wasm \
  --current pr_pool.wasm \
  --max-growth-bytes 2048 \
  --format markdown
```

## 3. Catch Hidden Single-Step Regressions from `soroban-testkit` `budget.json`

Aggregate totals can hide a +25% regression in `swap` when `deposit` improves by -25%. Always run `--per-step` against real `soroban-testkit` `budget.json` baselines:

```bash
soroban-bench diff \
  --baseline examples/testkit_amm_budget.json \
  --current pr_budget.json \
  --per-step \
  --threshold 5.0 \
  --format markdown
```

## 4. Profile Cross-Contract Call Trees & Export Flamegraphs

```bash
# Generate flamegraph folded stacks
soroban-bench profile examples/scenarios/liquidity_pool.toml --format folded > cpu.folded

# Generate a Mermaid call-tree diagram for PR reviews
soroban-bench profile examples/scenarios/liquidity_pool.toml --format mermaid
```

## 5. Forecast Protocol 23 Storage Portfolios & Optimize TTL Renewals

```bash
# Forecast multi-tier portfolio costs in stroops & XLM
soroban-bench rent --portfolio examples/storage_portfolio.toml --protocol 23

# Find the lowest-cost TTL renewal cadence over 365 days
soroban-bench rent --bytes 2048 --tier persistent --protocol 23 --optimize --horizon-days 365
```

## 6. Track Historical Trends & Spike Alerts

```bash
soroban-bench run examples/scenarios/liquidity_pool.toml \
  --metrics examples/testkit_amm_budget.json \
  --record --history .benchmarks/history.json

soroban-bench history liquidity-pool-stress --limit 15 --alert-threshold 5.0
```
