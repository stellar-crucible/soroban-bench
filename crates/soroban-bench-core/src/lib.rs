//! Soroban Bench Core: Macro-benchmarking, WASM inspection, gas profiling, and storage rent engine.
//!
//! # Quick Example
//!
//! ```rust
//! use soroban_bench_core::{
//!     IngestedMetrics, ProtocolVersion, StorageRentCalculator, StorageTier,
//! };
//!
//! let calculator = StorageRentCalculator::default();
//! let proj = calculator.project_rent(1_024, StorageTier::Persistent, 50_000);
//! assert!(proj.rent_90_days_stroops > proj.rent_30_days_stroops);
//!
//! let restore = calculator.project_restoration(1_024, ProtocolVersion::Protocol23);
//! assert!(restore.total_fee_stroops > 0);
//!
//! // Directly ingest a real `soroban-testkit` budget.json baseline
//! let testkit_json = r#"{"version":1,"cases":{"swap":{"cpu_insns":256406,"mem_bytes":47960}}}"#;
//! let ingested = IngestedMetrics::parse(testkit_json).unwrap();
//! assert_eq!(ingested.to_aggregate().cpu_instructions, 256_406);
//! ```

pub mod fuzz;
pub mod history;
pub mod ingest;
pub mod metrics;
pub mod profiler;
pub mod rent;
pub mod report;
pub mod scenario;
pub mod simulation;
pub mod wasm;

pub use fuzz::{
    DeterministicRng, FuzzDistribution, FuzzPercentiles, FuzzRunReport, FuzzRunner,
    GenerativeInputStrategy,
};
pub use history::{
    current_utc_timestamp, detect_git_ref, format_unix_utc, render_sparkline,
    BenchmarkHistoryStore, HistoricalBenchmarkRecord, ScenarioTrendReport, TrendEntry,
};
pub use ingest::{IngestError, IngestFormat, IngestedMetrics, PerStepDiffReport, PerStepDiffRow};
pub use metrics::{BenchmarkMetrics, MetricDiff};
pub use profiler::{ContractGasNode, HotLoopDetector, HotSpot};
pub use rent::{
    stroops_to_xlm, CadenceOptimizationReport, CadenceOption, PortfolioEntry,
    PortfolioEntryForecast, PortfolioForecast, ProtocolVersion, RentCalculation,
    RestorationEstimate, StoragePortfolio, StorageRentCalculator, StorageTier, STROOPS_PER_XLM,
};
pub use report::BenchmarkHtmlReporter;
pub use scenario::{
    BenchmarkScenario, ScenarioStep, StepResult, SubcallSpec, ValidationIssue, ValidationReport,
    ValidationSeverity,
};
pub use simulation::{NetworkCongestionProfile, SimulationOutcome};
pub use wasm::{
    build_synthetic_soroban_wasm, SorobanWasmMetadata, WasmAnalysisReport, WasmBudgetStatus,
    WasmBytecodeStats, WasmDiffReport, WasmInspectError, WasmSectionDelta, WasmSectionSummary,
    SOROBAN_MAINNET_WASM_LIMIT_BYTES, SOROBAN_WASM_WARN_RATIO,
};
