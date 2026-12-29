# soroban-bench-cli

[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](../../LICENSE)

Command-line interface for **Soroban Bench**, the continuous macro-benchmarking, gas call-tree profiler, and storage rent simulator for [Soroban](https://developers.stellar.org/docs/smart-contracts) smart contracts on the Stellar network.

Part of the **Stellar Crucible** smart contract engineering triad.

## Installation

```bash
cargo install soroban-bench-cli
```

Or install from the workspace source:

```bash
cargo install --path crates/soroban-bench-cli
```

## Commands

### 1. Execute Macro Benchmark Scenarios (`run`)

```bash
soroban-bench run scenarios/liquidity_pool.toml
```

Generate an interactive HTML report with Chart.js performance graphs:

```bash
soroban-bench run scenarios/liquidity_pool.toml --format html --output report.html
```

### 2. Nested Call-Tree Gas Profiling (`profile`)

Attributes CPU instructions and memory consumption across cross-contract invocation depths and highlights hot loops:

```bash
soroban-bench profile scenarios/liquidity_pool.toml
```

### 3. Network Congestion & Fee Surge Simulation (`simulate`)

Simulate execution under high concurrency and fee surges (e.g. 5x multiplier with 20 parallel callers):

```bash
soroban-bench simulate scenarios/liquidity_pool.toml --multiplier 5.0 --concurrency 20
```

### 4. Storage Rent & Archival Projections (`rent`)

Calculate retention fees and state archival restoration costs for a ledger entry:

```bash
soroban-bench rent --bytes 1024 --tier persistent
```

### 5. Regression Diff Guard (`diff`)

Compare metrics against a committed baseline (`.benchmarks/baseline.json`) in CI:

```bash
soroban-bench diff --baseline .benchmarks/baseline.json --current current_metrics.json --threshold 5.0
```

Format diff results as a GitHub PR comment markdown table:

```bash
soroban-bench diff --baseline .benchmarks/baseline.json --current current_metrics.json --format markdown
```

### 6. Inspect Compiled Soroban WASM Binaries (`wasm`)

Verify binary size against the 64 KiB Mainnet upload limit, list exported entrypoints, inspect Soroban host imports, and project code rent:

```bash
soroban-bench wasm target/wasm32-unknown-unknown/release/contract.wasm --protocol 23
soroban-bench wasm contract.wasm --format markdown
```

### 7. Validate Scenarios & Deterministic Fuzzing (`validate`, `fuzz`)

```bash
soroban-bench validate examples/scenarios/liquidity_pool.toml
soroban-bench fuzz examples/scenarios/liquidity_pool.toml --samples 500 --seed 42
```

### 8. Per-Step Regression Diff & `soroban-testkit` Ingestion

Diff two `soroban-testkit` `budget.json` files case-by-case to catch single-step regressions hidden by aggregate totals:

```bash
soroban-bench diff --baseline base_budget.json --current pr_budget.json --per-step --format markdown
```

### 9. View Benchmark History Trends, Sparklines & Pruning (`history`)

```bash
soroban-bench history liquidity-pool-stress --limit 10 --alert-threshold 5.0
soroban-bench history liquidity-pool-stress --prune 50 --format csv > trend.csv
```

## License

Licensed under the Apache License, Version 2.0. See [LICENSE](../../LICENSE) for details.
