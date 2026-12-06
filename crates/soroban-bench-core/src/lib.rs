//! Soroban Bench Core: Macro-benchmarking, gas profiling, and storage rent engine.
//!
//! # Quick Example
//!
//! ```rust
//! use soroban_bench_core::{ProtocolVersion, StorageRentCalculator, StorageTier};
//!
//! let calculator = StorageRentCalculator::default();
//! let proj = calculator.project_rent(1_024, StorageTier::Persistent, 50_000);
//! assert!(proj.rent_90_days_stroops > proj.rent_30_days_stroops);
//!
//! let restore = calculator.project_restoration(1_024, ProtocolVersion::Protocol22);
//! assert!(restore.total_fee_stroops > 0);
//! ```

pub mod fuzz;
pub mod history;
pub mod metrics;
pub mod profiler;
pub mod rent;
pub mod report;
pub mod scenario;
pub mod simulation;

pub use fuzz::{FuzzPercentiles, GenerativeInputStrategy};
pub use history::{
    current_utc_timestamp, detect_git_ref, format_unix_utc, BenchmarkHistoryStore,
    HistoricalBenchmarkRecord,
};
pub use metrics::{BenchmarkMetrics, MetricDiff};
pub use profiler::{ContractGasNode, HotLoopDetector, HotSpot};
pub use rent::{
    ProtocolVersion, RentCalculation, RestorationEstimate, StorageRentCalculator, StorageTier,
};
pub use report::BenchmarkHtmlReporter;
pub use scenario::{BenchmarkScenario, ScenarioStep, StepResult, SubcallSpec};
pub use simulation::{NetworkCongestionProfile, SimulationOutcome};
