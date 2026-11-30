# soroban-bench-core

[![Docs](https://docs.rs/soroban-bench-core/badge.svg)](https://docs.rs/soroban-bench-core)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)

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
use soroban_bench_core::{StorageRentCalculator, StorageTier, ProtocolVersion};

let calculator = StorageRentCalculator::default();

// Calculate 90-day retention rent for a 1 KB persistent storage entry
let rent_stroops = calculator.calculate_rent(1024, StorageTier::Persistent, 50_000);
println!("90-day rent: {} stroops", rent_stroops);

// Calculate Protocol 21 archival restoration fee
let restore_cost = calculator.calculate_restoration_cost(1024, ProtocolVersion::Protocol21);
println!("Restoration fee: {} stroops", restore_cost);
```

## License

Licensed under either of Apache License, Version 2.0 or MIT license at your option.
