# Changelog

All notable changes to `soroban-bench` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.8.0] - 2026-12-29

### Added
- **Compiled WASM Build Diffing (`wasm-diff`, `WasmDiffReport`)**: Side-by-side binary comparison between baseline and PR `.wasm` artifacts reporting exact section byte deltas, added/removed exported entrypoints, Soroban host import deltas, VM instantiation CPU delta, 365-day code rent delta, and `--max-growth-bytes` CI enforcement (closes #38).
- **TTL Renewal Cadence Optimizer (`rent --optimize`)**: Compares 7d–365d renewal schedules across Protocol 20–23 accounting for rent accrual and renewal tx inclusion fees to recommend the lowest-cost schedule with savings percentage (closes #39).
- **Interactive HTML Regression Diff Dashboard (`diff --format html`)**: Added `BenchmarkHtmlReporter::render_diff` rendering side-by-side Baseline vs Current Chart.js visualizations and color-coded per-step status badges (closes #40).
- **Bidirectional `soroban-testkit` `budget.json` Exporter (`run --export-testkit-baseline`)**: Exports scenario step metrics directly into canonical `{"version": 1, "cases": { ... }}` JSON loadable by `soroban-testkit-core::budget::BudgetBaseline` (closes #41).
- **Template Scaffolding (`soroban-bench init`)**: Generates validated AMM, escrow, and SEP-41 token `scenario.toml` and `storage_portfolio.toml` manifests (closes #42).
- **Real-World AMM & Escrow Benchmarking Playbook (`docs/src/playbook.md`)**: Complete production workflow guide (closes #43).

### Fixed
- Replaced stale non-existent API snippets in `docs/src/integration-with-testkit.md` with real `soroban-testkit-core` `BudgetGuard` / `BudgetSnapshot` and `budget.json` workflows.
- Updated `README.md` Mermaid architecture diagram, `scenarios.md`, `triad-tutorial.md` (with `--git` install and Protocol 23 / WASM workflow), and core crate documentation badge (linking directly to live mdBook Pages).

## [0.7.0] - 2026-12-29

### Added
- **Native `soroban-testkit` Artifact Ingestion (`ingest.rs`)**: Automatically parses real `soroban-testkit` `BudgetBaseline` (`budget.json`), `BudgetSnapshot`, and comparison JSON files alongside native `BenchmarkMetrics`, matching named cases directly to scenario steps (closes #23).
- **Pure-Rust Soroban WASM Binary Inspector (`wasm.rs`, `soroban-bench wasm`)**: Zero-dependency WebAssembly v1 binary parser auditing compiled contracts against the 64 KiB Mainnet upload limit, extracting `contractenvmetav0`/`contractspecv0` metadata, exported entrypoints, Soroban host import module counts, static bytecode instruction stats, VM instantiation CPU estimates, and Persistent code rent across Protocols 20–23.
- **Scenario Validator (`soroban-bench validate`)**: Validates TOML scenario structure, step uniqueness, positive iteration counts, budget ceilings, and recursive subcall trees (closes #30).
- **Deterministic Generative Workload Fuzzer (`soroban-bench fuzz`)**: Seeded pure-Rust `xorshift64*` PRNG supporting `uniform`, `heavy-tail`, and `boundary-burst` distributions with `min / p50 / p95 / p99 / max` CPU & memory bounds and budget breach telemetry (closes #27).
- **Per-Step Regression Diffing (`diff --per-step`)**: Compares individual steps or named `soroban-testkit` cases to catch single-step regressions hidden inside aggregate totals, with `text`, `markdown`, and `json` outputs (closes #29).
- **Protocol 23 & Multi-Entry Storage Portfolio Forecasting (`rent --portfolio --protocol 23`)**: Adds `ProtocolVersion::Protocol23` and `StoragePortfolio` TOML/JSON forecasting across Instance, Persistent, and Temporary tiers in stroops and XLM (closes #25).
- **Flamegraph Folded Stacks & Mermaid Call Trees (`profile --format folded|mermaid|json`)**: Exports Brendan Gregg folded-stack flamegraph inputs and Mermaid `flowchart TD` diagrams (closes #26).
- **History Sparklines, Regression Alerts, Pruning & CSV/JSON Exports**: Adds Unicode block sparklines, commit-over-commit delta percentages, `--limit`, `--prune`, `--alert-threshold`, and `--format text|json|csv` across `rent`, `simulate`, and `history` (closes #24, #28).

### Fixed
- Aligned `export-testkit` generated code and `README.md` examples with real `soroban-testkit-core` v0.5.0 APIs (`BudgetGuard::new`, `.cpu_ceiling`, `.mem_ceiling`, `BudgetSnapshot::capture(&env.cost_estimate().budget())`).
- Wired `rust-version.workspace = true` in both workspace crates to eliminate Cargo unused-workspace-field warnings.

## [0.6.0] - 2026-12-06

### Added
- **Budget Ceiling Enforcement**: `soroban-bench run` now evaluates `expected_max_cpu` and `expected_max_mem` per step via `StepResult::evaluate`, failing CI when limits are breached (configurable with `--no-fail-on-budget`).
- **Measured Metrics & Call-Tree Ingestion**: Added `--metrics <json>` to `run` and `--trace <json>` to `profile` for evaluating real `soroban-testkit` budget snapshots and cross-contract execution traces.
- **Scenario-Driven Call-Tree Profiling**: Extended `ScenarioStep` with optional `contract_id`, per-iteration cost parameters, and nested `[[steps.subcalls]]` definitions across all example scenarios.
- **Real UTC Timestamps & Pure-Rust Git Ref Resolution**: Replaced hardcoded history timestamps and `"HEAD"` refs with live UTC RFC 3339 timestamps (`current_utc_timestamp`) and zero-subprocess `.git/HEAD` resolution (`detect_git_ref`), with opt-in `--record`.
- **CLI Integration Test Suite & Rust Doc-Tests**: Added full CLI test coverage across all subcommands and compiling library doc-tests.
- **Full Apache-2.0 License**: Added complete Apache License 2.0 text matching the Stellar Crucible ecosystem.

### Fixed
- Fixed `soroban-bench-core/README.md` API example to call `project_rent` and `project_restoration`.
- Aligned `export-testkit` imports with `soroban_testkit_core::budget::BudgetSnapshot`.
- Ignored local `.benchmarks/history.json` to keep working trees clean.

## [0.5.0] - 2026-11-24

### Added
- **PR Markdown Diff Formatting (`--format markdown`)**: Formats benchmark regression diffs into GitHub PR comment tables for CI automation bots (closes #5).
- Multi-step aggregated metrics parsing and baseline comparison.
- **Drips Wave & Community Infrastructure**: Added `.github/FUNDING.yml` pointing to Drips Stellar Wave, `.github/CODEOWNERS`, `.github/dependabot.yml`, `.github/PULL_REQUEST_TEMPLATE.md`, and `.github/ISSUE_TEMPLATE/`.
- **Crate-Level Documentation**: Comprehensive crate-level `README.md` manifests for `soroban-bench-core` and `soroban-bench-cli` for crates.io publishing.

## [0.4.0] - 2026-11-24

### Added
- **Benchmark History Store (`BenchmarkHistoryStore`)**: Automatically records scenario execution runs into `.benchmarks/history.json` tracking timestamps, git commit references, and resource metrics (closes #8).
- **History CLI Subcommand (`soroban-bench history <scenario>`)**: View historical performance trends across commits and releases.

## [0.3.0] - 2026-11-24

### Added
- **Instruction Heatmap & Hot-Loop Detector (`HotLoopDetector`)**: Identifies methods exceeding configurable budget thresholds (>25%) and renders ASCII heatmap bars (`[████████░░]`) (closes #4).
- **Benchmark Scenarios**: Added realistic scenarios for Automated Market Makers (`examples/scenarios/liquidity_pool.toml`) and DAO Timelocks (`examples/scenarios/governance_timelock.toml`).
- **End-to-End Triad Tutorial**: Published comprehensive tutorial connecting `soroban-guard`, `soroban-testkit`, and `soroban-bench`.
- Community governance policies: `SECURITY.md` and `CODE_OF_CONDUCT.md`.

## [0.2.0] - 2026-11-24

### Added
- **Interactive HTML Report (`BenchmarkHtmlReporter`)**: Standalone responsive performance dashboard with embedded Chart.js visualizations.
- **Call-Tree Gas Profiling (`ContractGasNode`)**: Hierarchical call attribution across cross-contract invocation depths.
- **Generative Scenario Fuzzing**: `GenerativeInputStrategy` with percentile calculations (`p50`, `p95`, `p99`).
- High-level Mermaid architecture flowchart in `README.md`.

## [0.1.0] - 2026-11-24

### Added
- Initial release of Soroban Bench macro-benchmarking engine.
- Declarative TOML macro scenario runner.
- Storage rent calculator modeling 30, 90, and 365-day TTL retention and Protocol 20–22 state archival restoration.
- Network congestion and fee surge emulator.
- `export-testkit` budget invariant synthesizer.
