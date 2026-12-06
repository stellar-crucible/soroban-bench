# Changelog

All notable changes to `soroban-bench` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
