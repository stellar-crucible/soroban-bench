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

### 6. View Benchmark History Trends (`history`)

```bash
soroban-bench history scenarios/liquidity_pool.toml
```

## License

Licensed under the Apache License, Version 2.0. See [LICENSE](../../LICENSE) for details.
