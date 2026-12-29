# soroban-bench-core

[![crates.io](https://img.shields.io/crates/v/soroban-bench-core?label=crates.io&color=brightgreen)](https://crates.io/crates/soroban-bench-core)
[![Docs](https://img.shields.io/badge/docs-mdBook-blue.svg)](https://stellar-crucible.github.io/soroban-bench/)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](../../LICENSE)

Core macro-benchmarking, gas call-tree profiling, network congestion emulation, and storage rent projection engine for [Soroban](https://developers.stellar.org/docs/smart-contracts) smart contracts on the Stellar network.

Part of the **Stellar Crucible** smart contract engineering triad.

## Overview

`soroban-bench-core` provides the programmatic benchmarking and cost modeling engine for Soroban developers:
- **Real `soroban-testkit` Ingestion (`ingest`)**: Natively parses `soroban-testkit` `BudgetBaseline` (`budget.json`), `BudgetSnapshot`, and comparison JSON files alongside native `BenchmarkMetrics`, with per-step regression diffing.
- **Pure-Rust Soroban WASM Inspector (`wasm`)**: Zero-dependency WebAssembly v1 binary decoder validating the 64 KiB Mainnet upload cap, Soroban metadata (`contractenvmetav0` / `contractspecv0`), exported entrypoints, host import inventory, bytecode stats, and code storage rent.
- **Macro Scenario Workloads & Validator (`scenario`)**: Multi-step user flows with schema validation, iteration counts, and CPU/memory budget ceilings.
- **Deterministic Workload Fuzzing (`fuzz`)**: Seeded `xorshift64*` PRNG across `Uniform`, `HeavyTail`, and `BoundaryBurst` distributions reporting `min / p50 / p95 / p99 / max`.
- **Hierarchical Call-Tree Profiling (`profiler`)**: Profile nested sub-invocations (`ContractGasNode`) with hot-loop heatmaps, Brendan Gregg folded flamegraph stacks, and Mermaid flowcharts.
- **Network Congestion Simulation (`simulation`)**: Model fee surges (1.0x to 25.0x) and transaction collision contention under peak ledger loads.
- **Protocol 20–23 Storage Rent & Portfolio Forecaster (`rent`)**: Projections across Persistent, Instance, and Temporary tiers with multi-entry `StoragePortfolio` CSV/JSON reporting and XLM conversions.
- **Benchmark History Trends (`history`)**: Track performance across commits with Unicode sparklines, commit-over-commit delta `%`, spike alerts, and store pruning.

## Usage Example

```rust
use soroban_bench_core::{ProtocolVersion, StorageRentCalculator, StorageTier};

let calculator = StorageRentCalculator::default();

// Project 30 / 90 / 365-day retention rent for a 1 KB persistent storage entry
let projection = calculator.project_rent(1024, StorageTier::Persistent, 50_000);
println!("90-day rent: {} stroops", projection.rent_90_days_stroops);

// Project custom 180-day retention rent
let rent_180d = calculator.project_rent_for_days(1024, StorageTier::Persistent, 180);
println!("180-day rent: {} stroops", rent_180d);

// Project Protocol 21 archival restoration fee
let restore = calculator.project_restoration(1024, ProtocolVersion::Protocol21);
println!("Restoration fee: {} stroops", restore.total_fee_stroops);
```

## License

Licensed under the Apache License, Version 2.0. See [LICENSE](../../LICENSE) for details.
