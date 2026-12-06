# soroban-bench-core

[![Docs](https://docs.rs/soroban-bench-core/badge.svg)](https://docs.rs/soroban-bench-core)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](../../LICENSE)

Core macro-benchmarking, gas call-tree profiling, network congestion emulation, and storage rent projection engine for [Soroban](https://developers.stellar.org/docs/smart-contracts) smart contracts on the Stellar network.

Part of the **Stellar Crucible** smart contract engineering triad.

## Overview

`soroban-bench-core` provides the programmatic benchmarking and cost modeling engine for Soroban developers:
- **Macro Scenario Workloads**: Execute multi-step user flows across contracts with configurable iteration counts and CPU/memory budget thresholds.
- **Hierarchical Call-Tree Profiling**: Profile nested sub-invocations (`ContractGasNode`) with depth attribution and hot-loop instruction heatmaps.
- **Network Congestion Simulation**: Model fee surges (1.0x to 25.0x) and transaction collision contention under peak ledger loads.
- **Protocol-Aware Storage Rent Calculator**: Accurate projections for 30, 90, and 365-day retention rent across Persistent, Instance, and Temporary storage tiers, plus Protocol 20–22 state archival restoration costs.
- **Benchmark History & Regression Store**: Track performance baselines across Git commits and releases (`.benchmarks/history.json`).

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
