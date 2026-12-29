# Macro Scenarios

Macro scenarios define realistic, multi-step contract execution workflows simulating actual on-chain user journeys under configurable iterations.

## Scenario Schema

Define benchmark scenarios in TOML format:

```toml
name = "dex-liquidity-stress"
description = "Stress test liquidity pool swaps under sequential load"

[[steps]]
name = "seed-liquidity"
contract_method = "deposit"
iterations = 20
expected_max_cpu = 1500000
expected_max_mem = 80000

[[steps]]
name = "sequential-swaps"
contract_method = "swap"
iterations = 100
expected_max_cpu = 900000
expected_max_mem = 45000
```

## Running Scenarios

Run scenarios and output JSON metrics for automated CI diffing:

```bash
soroban-bench run scenarios/dex_stress.toml --output results.json
```

Generate an interactive standalone HTML report with Chart.js visualization:

```bash
soroban-bench run scenarios/dex_stress.toml --format html --output report.html
```

## Scaffolding & Validating Scenarios

Scaffold starter scenario and storage portfolio manifests for AMM, escrow, or SEP-41 token contracts:

```bash
soroban-bench init --template amm --dir benchmarks
```

Validate scenario syntax, step uniqueness, iteration counts, budget ceilings, and subcall hierarchies before running CI:

```bash
soroban-bench validate examples/scenarios/liquidity_pool.toml
soroban-bench validate examples/scenarios/liquidity_pool.toml --format json
```

## Deterministic Generative Workload Fuzzing

Stress-test step budgets with reproducible seeded workloads (`uniform`, `heavy-tail`, or `boundary-burst`) reporting `min / p50 / p95 / p99 / max` and ceiling breach rates:

```bash
soroban-bench fuzz examples/scenarios/liquidity_pool.toml \
  --samples 500 \
  --seed 42 \
  --distribution heavy-tail
```

## Network Congestion Simulation

Simulate how scenarios behave during ledger fee surges and concurrent invocation contention:

```bash
soroban-bench simulate scenarios/dex_stress.toml --multiplier 10.0 --concurrency 50
```
