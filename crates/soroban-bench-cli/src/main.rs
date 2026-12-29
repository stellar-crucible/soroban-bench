use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use colored::Colorize;
use soroban_bench_core::{
    detect_git_ref, stroops_to_xlm, BenchmarkHistoryStore, BenchmarkHtmlReporter, BenchmarkMetrics,
    BenchmarkScenario, ContractGasNode, FuzzDistribution, FuzzRunner, HotLoopDetector,
    IngestedMetrics, NetworkCongestionProfile, PerStepDiffReport, ProtocolVersion, StepResult,
    StoragePortfolio, StorageRentCalculator, StorageTier, ValidationSeverity, WasmAnalysisReport,
    WasmBudgetStatus, WasmDiffReport, SOROBAN_MAINNET_WASM_LIMIT_BYTES,
};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "soroban-bench",
    about = "Macro-benchmarking, WASM inspection, gas regression profiling, and rent simulation for Soroban contracts",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum)]
enum DistributionArg {
    Uniform,
    HeavyTail,
    BoundaryBurst,
}

impl From<DistributionArg> for FuzzDistribution {
    fn from(arg: DistributionArg) -> Self {
        match arg {
            DistributionArg::Uniform => FuzzDistribution::Uniform,
            DistributionArg::HeavyTail => FuzzDistribution::HeavyTail,
            DistributionArg::BoundaryBurst => FuzzDistribution::BoundaryBurst,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Execute a benchmark scenario against smart contracts or measured soroban-testkit JSON
    Run {
        /// Path to scenario TOML file
        scenario: PathBuf,

        /// Optional JSON file containing measured BenchmarkMetrics or soroban-testkit budget.json
        #[arg(long)]
        metrics: Option<PathBuf>,

        /// Save execution results to JSON or HTML file
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// Output format (text or html)
        #[arg(long, default_value = "text")]
        format: String,

        /// Record this run into the benchmark history store
        #[arg(long)]
        record: bool,

        /// Path to the benchmark history JSON file (used with --record)
        #[arg(long, default_value = ".benchmarks/history.json")]
        history: PathBuf,

        /// Do not exit with an error if a step breaches expected_max_cpu or expected_max_mem
        #[arg(long)]
        no_fail_on_budget: bool,

        /// Export step results directly into canonical `soroban-testkit` budget.json v1 format
        #[arg(long)]
        export_testkit_baseline: Option<PathBuf>,
    },

    /// Scaffold starter benchmark scenario and storage portfolio manifests
    Init {
        /// Preset template: amm, escrow, or token
        #[arg(long, default_value = "amm")]
        template: String,

        /// Destination directory for generated files
        #[arg(long, default_value = "benchmarks")]
        dir: PathBuf,

        /// Overwrite existing files if present
        #[arg(long)]
        force: bool,
    },

    /// Compare two compiled Soroban `.wasm` artifacts for binary size, export, import, and rent deltas
    WasmDiff {
        /// Baseline `.wasm` artifact
        #[arg(short, long)]
        baseline: PathBuf,

        /// Current `.wasm` artifact
        #[arg(short, long)]
        current: PathBuf,

        /// Stellar protocol version for code rent delta (20, 21, 22, or 23)
        #[arg(long, default_value_t = 23)]
        protocol: u32,

        /// Maximum allowed byte growth before failing CI
        #[arg(long)]
        max_growth_bytes: Option<usize>,

        /// Maximum absolute binary size in bytes (Mainnet default: 65536)
        #[arg(long, default_value_t = SOROBAN_MAINNET_WASM_LIMIT_BYTES)]
        max_bytes: usize,

        /// Output format (text, markdown, or json)
        #[arg(long, default_value = "text")]
        format: String,
    },

    /// Validate a scenario TOML file for schema completeness and budget sanity
    Validate {
        /// Path to scenario TOML file
        scenario: PathBuf,

        /// Output format (text or json)
        #[arg(long, default_value = "text")]
        format: String,
    },

    /// Inspect a compiled Soroban .wasm binary for 64 KiB upload caps, entrypoints, imports, and code rent
    Wasm {
        /// Path to compiled Soroban `.wasm` artifact
        artifact: PathBuf,

        /// Stellar protocol version for code restoration estimate (20, 21, 22, or 23)
        #[arg(long, default_value_t = 23)]
        protocol: u32,

        /// Maximum allowed WASM binary size in bytes (Soroban Mainnet default: 65536)
        #[arg(long, default_value_t = SOROBAN_MAINNET_WASM_LIMIT_BYTES)]
        max_bytes: usize,

        /// Output format (text, markdown, or json)
        #[arg(long, default_value = "text")]
        format: String,

        /// Do not fail if binary exceeds --max-bytes
        #[arg(long)]
        no_fail_on_limit: bool,
    },

    /// Run deterministic generative workload fuzzing and report min/p50/p95/p99/max bounds
    Fuzz {
        /// Path to scenario TOML file
        scenario: PathBuf,

        /// Number of fuzzed execution samples per step
        #[arg(long, default_value_t = 500)]
        samples: usize,

        /// Deterministic PRNG seed for reproducible fuzz runs
        #[arg(long, default_value_t = 42)]
        seed: u64,

        /// Workload variance distribution
        #[arg(long, value_enum, default_value_t = DistributionArg::HeavyTail)]
        distribution: DistributionArg,

        /// Output format (text or json)
        #[arg(long, default_value = "text")]
        format: String,
    },

    /// Profile nested cross-contract invocation gas attribution (text, mermaid, folded, or json)
    Profile {
        /// Path to scenario TOML file
        scenario: PathBuf,

        /// Optional JSON file containing measured ContractGasNode call trees
        #[arg(long)]
        trace: Option<PathBuf>,

        /// Output format (text, mermaid, folded, or json)
        #[arg(long, default_value = "text")]
        format: String,
    },

    /// Simulate scenario execution under network congestion and fee surges
    Simulate {
        /// Path to scenario TOML file
        scenario: PathBuf,

        /// Fee surge multiplier (e.g. 1.0, 5.0, 25.0)
        #[arg(short, long, default_value_t = 5.0)]
        multiplier: f64,

        /// Concurrency level (number of parallel synthetic callers)
        #[arg(short, long, default_value_t = 10)]
        concurrency: u32,

        /// Output format (text, json, or csv)
        #[arg(long, default_value = "text")]
        format: String,
    },

    /// Calculate storage rent projections, Protocol 20-23 restoration fees, or portfolio forecasts
    Rent {
        /// Ledger entry size in bytes (ignored when --portfolio is provided)
        #[arg(short, long, default_value_t = 1024)]
        bytes: usize,

        /// Storage tier: persistent, instance, or temporary
        #[arg(short, long, default_value = "persistent")]
        tier: String,

        /// Target TTL in ledgers
        #[arg(long, default_value_t = 50_000)]
        ttl: u32,

        /// Custom retention duration in days
        #[arg(long)]
        days: Option<u32>,

        /// Stellar protocol version (20, 21, 22, or 23)
        #[arg(long, default_value_t = 23)]
        protocol: u32,

        /// Optional multi-entry storage portfolio TOML or JSON file
        #[arg(long)]
        portfolio: Option<PathBuf>,

        /// Compare TTL renewal cadences (7d..365d) and recommend the lowest-cost schedule
        #[arg(long)]
        optimize: bool,

        /// Planning horizon in days when `--optimize` is enabled
        #[arg(long, default_value_t = 365)]
        horizon_days: u32,

        /// Estimated base transaction fee per renewal in stroops (used with `--optimize`)
        #[arg(long, default_value_t = 10_000)]
        tx_fee: i64,

        /// Output format (text, json, or csv)
        #[arg(long, default_value = "text")]
        format: String,
    },

    /// Compare two benchmark or soroban-testkit budget.json files to detect gas regressions
    Diff {
        /// Baseline metrics JSON or soroban-testkit budget.json file
        #[arg(short, long)]
        baseline: PathBuf,

        /// Current metrics JSON or soroban-testkit budget.json file
        #[arg(short, long)]
        current: PathBuf,

        /// Maximum allowed percentage regression before erroring (default 5.0%)
        #[arg(short, long, default_value_t = 5.0)]
        threshold: f64,

        /// Output format (text, markdown, json, or html)
        #[arg(long, default_value = "text")]
        format: String,

        /// Compare each step or named testkit case individually (catches hidden step regressions)
        #[arg(long)]
        per_step: bool,

        /// Optional scenario TOML to label positional steps in --per-step mode
        #[arg(long)]
        scenario: Option<PathBuf>,
    },

    /// Export benchmark workload as a soroban-testkit-core BudgetGuard / BudgetSnapshot test harness
    ExportTestkit {
        /// Path to scenario TOML file
        scenario: PathBuf,

        /// Output path for generated test
        #[arg(short, long, default_value = "tests/benchmark_invariant.rs")]
        output: PathBuf,
    },

    /// View historical performance trends with sparklines, regression alerts, and pruning
    History {
        /// Scenario name to inspect
        #[arg(default_value = "liquidity-pool-stress")]
        scenario: String,

        /// Path to historical store file
        #[arg(long, default_value = ".benchmarks/history.json")]
        store: PathBuf,

        /// Display only the most recent N runs
        #[arg(long)]
        limit: Option<usize>,

        /// Prune store to keep only the most recent N runs for this scenario
        #[arg(long)]
        prune: Option<usize>,

        /// Percentage jump threshold for flagging commit-over-commit regression alerts
        #[arg(long, default_value_t = 5.0)]
        alert_threshold: f64,

        /// Output format (text, json, or csv)
        #[arg(long, default_value = "text")]
        format: String,
    },
}

fn parse_protocol(protocol: u32) -> ProtocolVersion {
    match protocol {
        20 => ProtocolVersion::Protocol20,
        21 => ProtocolVersion::Protocol21,
        22 => ProtocolVersion::Protocol22,
        _ => ProtocolVersion::Protocol23,
    }
}

fn parse_trace_nodes(content: &str) -> Result<Vec<ContractGasNode>> {
    if let Ok(list) = serde_json::from_str::<Vec<ContractGasNode>>(content) {
        return Ok(list);
    }
    let single: ContractGasNode = serde_json::from_str(content)?;
    Ok(vec![single])
}

fn print_gas_node(node: &ContractGasNode, root_total: u64) {
    let indent = "  ".repeat(node.depth);
    let branch = if node.depth == 0 { "▪" } else { "└──" };
    let pct = node.attribution_pct(root_total);
    println!(
        "{}{} [{}] {}::{} ({} CPU instructions, {} bytes mem, {:.1}%)",
        indent,
        branch.cyan(),
        node.depth,
        node.contract_id.bold(),
        node.method.yellow(),
        node.cpu_instructions,
        node.memory_bytes,
        pct
    );
    for child in &node.children {
        print_gas_node(child, root_total);
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    run_cli(cli)
}

fn run_cli(cli: Cli) -> Result<()> {
    match cli.command {
        Commands::Init {
            template,
            dir,
            force,
        } => {
            std::fs::create_dir_all(&dir)?;
            let scenario_path = dir.join("scenario.toml");
            let portfolio_path = dir.join("storage_portfolio.toml");
            if !force && (scenario_path.exists() || portfolio_path.exists()) {
                anyhow::bail!(
                    "Scaffold files already exist in `{}`. Pass `--force` to overwrite.",
                    dir.display()
                );
            }

            let scenario_toml = match template.to_lowercase().as_str() {
                "escrow" => {
                    "\
name = \"milestone-escrow-bench\"
description = \"Milestone escrow lifecycle benchmark\"

[[steps]]
name = \"initialize-escrow\"
contract_id = \"EscrowContract\"
contract_method = \"initialize\"
iterations = 5
base_cpu_per_iter = 180000
base_mem_per_iter = 9000
expected_max_cpu = 1500000
expected_max_mem = 80000

[[steps]]
name = \"approve-milestone\"
contract_id = \"EscrowContract\"
contract_method = \"approve_milestone\"
iterations = 25
base_cpu_per_iter = 260000
base_mem_per_iter = 14000
expected_max_cpu = 8000000
expected_max_mem = 450000
"
                }
                "token" => {
                    "\
name = \"sep41-token-bench\"
description = \"SEP-41 token mint, transfer, and burn workload\"

[[steps]]
name = \"mint-supply\"
contract_id = \"TokenContract\"
contract_method = \"mint\"
iterations = 20
base_cpu_per_iter = 160000
base_mem_per_iter = 8000
expected_max_cpu = 4500000
expected_max_mem = 250000

[[steps]]
name = \"transfer-batch\"
contract_id = \"TokenContract\"
contract_method = \"transfer\"
iterations = 100
base_cpu_per_iter = 190000
base_mem_per_iter = 9500
expected_max_cpu = 25000000
expected_max_mem = 1200000
"
                }
                _ => {
                    "\
name = \"amm-liquidity-bench\"
description = \"Constant-product AMM deposit, swap, and withdraw workload\"

[[steps]]
name = \"deposit-liquidity\"
contract_id = \"ConstantProductPool\"
contract_method = \"deposit\"
iterations = 20
base_cpu_per_iter = 350000
base_mem_per_iter = 65000
expected_max_cpu = 9000000
expected_max_mem = 1600000

[[steps]]
name = \"swap-exact-in\"
contract_id = \"ConstantProductPool\"
contract_method = \"swap\"
iterations = 50
base_cpu_per_iter = 260000
base_mem_per_iter = 48000
expected_max_cpu = 16000000
expected_max_mem = 3000000
"
                }
            };

            let portfolio_toml = "\
name = \"contract-storage-portfolio\"

[[entries]]
name = \"instance-config\"
bytes = 2048
tier = \"instance\"
count = 1
ttl_ledgers = 518400

[[entries]]
name = \"user-balances\"
bytes = 256
tier = \"persistent\"
count = 500
ttl_ledgers = 518400
";

            std::fs::write(&scenario_path, scenario_toml)?;
            std::fs::write(&portfolio_path, portfolio_toml)?;
            println!(
                "{}",
                format!(
                    "✔ Scaffolded `{}` and `{}` (template: {})",
                    scenario_path.display(),
                    portfolio_path.display(),
                    template
                )
                .green()
                .bold()
            );
        }

        Commands::WasmDiff {
            baseline,
            current,
            protocol,
            max_growth_bytes,
            max_bytes,
            format,
        } => {
            let proto = parse_protocol(protocol);
            let base_rep = WasmAnalysisReport::inspect_file(&baseline, proto, max_bytes)?;
            let curr_rep = WasmAnalysisReport::inspect_file(&current, proto, max_bytes)?;
            let diff = WasmDiffReport::compare(&base_rep, &curr_rep, max_growth_bytes);

            match format.to_lowercase().as_str() {
                "json" => println!("{}", serde_json::to_string_pretty(&diff)?),
                "markdown" | "md" => println!("{}", diff.render_markdown()),
                _ => {
                    println!("{}", "=== Soroban WASM Build Diff ===".bold().cyan());
                    println!(
                        "  Binary Size:      {} B -> {} B ({:+} B, {:+.2}%)",
                        diff.baseline_size_bytes,
                        diff.current_size_bytes,
                        diff.size_delta_bytes,
                        diff.size_delta_pct
                    );
                    println!(
                        "  Limit Utilization: {:.1}% of {} B",
                        diff.current_utilization_pct, diff.limit_bytes
                    );
                    println!("  Instantiate CPU:  {:+} insns", diff.instantiate_cpu_delta);
                    println!(
                        "  365d Code Rent:   {:+} stroops",
                        diff.rent_365d_delta_stroops
                    );
                    if !diff.added_exports.is_empty() {
                        println!("  Added Exports:    {}", diff.added_exports.join(", "));
                    }
                    if !diff.removed_exports.is_empty() {
                        println!("  Removed Exports:  {}", diff.removed_exports.join(", "));
                    }
                }
            }

            if diff.exceeds_growth_limit {
                anyhow::bail!(
                    "WASM binary growth ({:+} B, total {} B) breached limit.",
                    diff.size_delta_bytes,
                    diff.current_size_bytes
                );
            }
        }

        Commands::Validate { scenario, format } => {
            let content = std::fs::read_to_string(&scenario)?;
            let sc = BenchmarkScenario::from_toml(&content)?;
            let report = sc.validate();

            if format.eq_ignore_ascii_case("json") {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "{}",
                    format!(
                        "=== Scenario Validation: `{}` ({} step(s)) ===",
                        report.scenario_name, report.step_count
                    )
                    .bold()
                    .cyan()
                );
                if report.issues.is_empty() {
                    println!(
                        "{}",
                        "✔ Scenario schema and budgets are valid.".green().bold()
                    );
                } else {
                    for issue in &report.issues {
                        let badge = match issue.severity {
                            ValidationSeverity::Error => "[ERROR]".red().bold(),
                            ValidationSeverity::Warning => "[WARN]".yellow().bold(),
                        };
                        let loc = issue
                            .step
                            .as_deref()
                            .map(|s| format!("step `{s}`."))
                            .unwrap_or_default();
                        println!("  {} {}{}: {}", badge, loc, issue.field, issue.message);
                    }
                }
            }

            if !report.valid {
                anyhow::bail!(
                    "Scenario validation failed with {} error(s).",
                    report.error_count()
                );
            }
        }

        Commands::Wasm {
            artifact,
            protocol,
            max_bytes,
            format,
            no_fail_on_limit,
        } => {
            let proto = parse_protocol(protocol);
            let report = WasmAnalysisReport::inspect_file(&artifact, proto, max_bytes)?;

            match format.to_lowercase().as_str() {
                "json" => println!("{}", serde_json::to_string_pretty(&report)?),
                "markdown" | "md" => println!("{}", report.render_markdown()),
                _ => {
                    let status_badge = match report.status {
                        WasmBudgetStatus::Pass => "PASS".green().bold(),
                        WasmBudgetStatus::Warn => "WARN (>80% OF LIMIT)".yellow().bold(),
                        WasmBudgetStatus::ExceedsLimit => "EXCEEDS LIMIT".red().bold(),
                    };
                    println!(
                        "{}",
                        format!("=== Soroban WASM Inspection: {} ===", artifact.display())
                            .bold()
                            .cyan()
                    );
                    println!(
                        "  Binary Size:           {} B / {} B ({:.1}%) [{}]",
                        report.size_bytes, report.limit_bytes, report.utilization_pct, status_badge
                    );
                    println!(
                        "  Exported Entrypoints:  {} ({})",
                        report.exported_entrypoints.len(),
                        if report.exported_entrypoints.is_empty() {
                            "none".to_string()
                        } else {
                            report.exported_entrypoints.join(", ")
                        }
                    );
                    println!(
                        "  Defined Functions:     {} ({} B bytecode, {} opcodes: {} loops, {} calls, {} mem ops)",
                        report.bytecode.function_count,
                        report.bytecode.total_bytecode_bytes,
                        report.bytecode.total_opcodes,
                        report.bytecode.loop_ops,
                        report.bytecode.call_ops,
                        report.bytecode.memory_ops
                    );
                    println!(
                        "  Linear Memory:         {} initial page(s) ({} KiB)",
                        report.linear_memory_initial_pages,
                        report.linear_memory_initial_pages * 64
                    );
                    println!("  Host Imports:          {}", report.total_imports);
                    for (module, count) in &report.host_imports_by_module {
                        println!("    • {:<22} {}", module, count);
                    }
                    if let Some(iv) = report.soroban_metadata.interface_protocol_version {
                        println!("  Soroban Env Protocol:  v{}", iv);
                    }
                    println!(
                        "  Est. Instantiate CPU:  {} instructions",
                        report.estimated_instantiate_cpu
                    );
                    println!(
                        "  Code Rent (365d):      {} stroops ({:.4} XLM)",
                        report.wasm_rent.rent_365_days_stroops,
                        stroops_to_xlm(report.wasm_rent.rent_365_days_stroops)
                    );
                    println!(
                        "  Restoration ({:?}): {} stroops",
                        report.wasm_restoration.protocol, report.wasm_restoration.total_fee_stroops
                    );
                }
            }

            if report.status == WasmBudgetStatus::ExceedsLimit && !no_fail_on_limit {
                anyhow::bail!(
                    "WASM binary size {} B exceeds configured limit {} B.",
                    report.size_bytes,
                    report.limit_bytes
                );
            }
        }

        Commands::Fuzz {
            scenario,
            samples,
            seed,
            distribution,
            format,
        } => {
            let content = std::fs::read_to_string(&scenario)?;
            let sc = BenchmarkScenario::from_toml(&content)?;
            let reports = FuzzRunner::run_scenario(&sc, samples, seed, distribution.into());

            if format.eq_ignore_ascii_case("json") {
                println!("{}", serde_json::to_string_pretty(&reports)?);
            } else {
                println!(
                    "{}",
                    format!(
                        "=== Generative Workload Fuzzing: `{}` ({} samples, seed={}) ===",
                        sc.name, samples, seed
                    )
                    .bold()
                    .magenta()
                );
                println!();
                for r in &reports {
                    println!(
                        "Step `{}` (`{}`):",
                        r.step_name.bold(),
                        r.contract_method.cyan()
                    );
                    println!(
                        "  CPU:    min={}  p50={}  p95={}  p99={}  max={}",
                        r.min_cpu,
                        r.percentiles.p50_cpu,
                        r.percentiles.p95_cpu,
                        r.percentiles.p99_cpu,
                        r.max_cpu
                    );
                    println!(
                        "  Memory: min={}B  p50={}B  p95={}B  p99={}B  max={}B",
                        r.min_memory,
                        r.percentiles.p50_memory,
                        r.percentiles.p95_memory,
                        r.percentiles.p99_memory,
                        r.max_memory
                    );
                    println!(
                        "  Budget Breaches: {} / {} ({:.2}%)",
                        r.budget_breaches, r.samples, r.breach_rate_pct
                    );
                    println!();
                }
            }
        }

        Commands::Rent {
            bytes,
            tier,
            ttl,
            days,
            protocol,
            portfolio,
            optimize,
            horizon_days,
            tx_fee,
            format,
        } => {
            let proto_ver = parse_protocol(protocol);
            let calc = StorageRentCalculator::for_protocol(proto_ver);

            if optimize {
                let storage_tier = match tier.to_lowercase().as_str() {
                    "instance" => StorageTier::Instance,
                    "temporary" => StorageTier::Temporary,
                    _ => StorageTier::Persistent,
                };
                let opt = calc.optimize_renewal_cadence(
                    bytes,
                    storage_tier,
                    proto_ver,
                    horizon_days,
                    tx_fee,
                );
                match format.to_lowercase().as_str() {
                    "json" => println!("{}", serde_json::to_string_pretty(&opt)?),
                    "csv" => {
                        println!("interval_days,renewals,rent_stroops,tx_fees_stroops,total_cost_stroops");
                        for o in &opt.options {
                            println!(
                                "{},{},{},{},{}",
                                o.interval_days,
                                o.renewals_per_horizon,
                                o.rent_stroops,
                                o.tx_fees_stroops,
                                o.total_cost_stroops
                            );
                        }
                    }
                    _ => {
                        println!(
                            "{}",
                            format!(
                                "=== TTL Renewal Cadence Optimizer ({} B {:?}, {:?}, {}d horizon) ===",
                                opt.entry_bytes, opt.tier, opt.protocol, opt.horizon_days
                            )
                            .bold()
                            .cyan()
                        );
                        println!(
                            "  Recommended Interval: Every {} days ({} stroops / {:.6} XLM, saves {:.1}% vs frequent renewal)\n",
                            opt.recommended_interval_days.to_string().green().bold(),
                            opt.recommended_total_stroops,
                            stroops_to_xlm(opt.recommended_total_stroops),
                            opt.savings_vs_frequent_pct
                        );
                        println!(
                            "  {:<12} {:<10} {:<14} {:<14} {:<14}",
                            "INTERVAL", "RENEWALS", "RENT (STR)", "TX FEES (STR)", "TOTAL (STR)"
                        );
                        println!("  {}", "-".repeat(66));
                        for o in &opt.options {
                            let mark = if o.interval_days == opt.recommended_interval_days {
                                " <-- OPTIMAL"
                            } else {
                                ""
                            };
                            println!(
                                "  {:<12} {:<10} {:<14} {:<14} {}{}",
                                format!("{}d", o.interval_days),
                                o.renewals_per_horizon,
                                o.rent_stroops,
                                o.tx_fees_stroops,
                                o.total_cost_stroops,
                                mark.green().bold()
                            );
                        }
                    }
                }
                return Ok(());
            }

            if let Some(portfolio_path) = portfolio {
                let raw = std::fs::read_to_string(&portfolio_path)?;
                let parsed = StoragePortfolio::parse(&raw).map_err(|e| anyhow::anyhow!("{e}"))?;
                let forecast = calc.forecast_portfolio(&parsed, proto_ver);

                match format.to_lowercase().as_str() {
                    "json" => println!("{}", serde_json::to_string_pretty(&forecast)?),
                    "csv" => print!("{}", forecast.render_csv()),
                    _ => {
                        println!(
                            "{}",
                            format!(
                                "=== Storage Portfolio Forecast: `{}` ({:?}) ===",
                                forecast.portfolio_name, forecast.protocol
                            )
                            .bold()
                            .cyan()
                        );
                        println!(
                            "  {:<22} {:<11} {:<8} {:<10} {:<14} {:<14}",
                            "ENTRY", "TIER", "COUNT", "BYTES", "365d RENT", "RESTORE"
                        );
                        println!("  {}", "-".repeat(82));
                        for e in &forecast.entries {
                            println!(
                                "  {:<22} {:<11} {:<8} {:<10} {:<14} {:<14}",
                                e.name,
                                format!("{:?}", e.tier),
                                e.count,
                                e.total_bytes,
                                format!("{} str", e.rent_365_days_stroops),
                                format!("{} str", e.restoration_total_stroops)
                            );
                        }
                        println!("  {}", "-".repeat(82));
                        println!(
                            "  Total Entries:       {} ({} bytes)",
                            forecast.total_entries, forecast.total_bytes
                        );
                        println!(
                            "  Total 30d Rent:      {} stroops ({:.6} XLM)",
                            forecast.total_rent_30_days_stroops,
                            stroops_to_xlm(forecast.total_rent_30_days_stroops)
                        );
                        println!(
                            "  Total 90d Rent:      {} stroops ({:.6} XLM)",
                            forecast.total_rent_90_days_stroops,
                            stroops_to_xlm(forecast.total_rent_90_days_stroops)
                        );
                        println!(
                            "  Total 365d Rent:     {} stroops ({:.6} XLM)",
                            forecast.total_rent_365_days_stroops,
                            stroops_to_xlm(forecast.total_rent_365_days_stroops)
                        );
                        println!(
                            "  Worst-Case Restore:  {} stroops ({:.6} XLM)",
                            forecast.total_restoration_stroops,
                            stroops_to_xlm(forecast.total_restoration_stroops)
                        );
                    }
                }
                return Ok(());
            }

            let storage_tier = match tier.to_lowercase().as_str() {
                "instance" => StorageTier::Instance,
                "temporary" => StorageTier::Temporary,
                _ => StorageTier::Persistent,
            };

            let proj = calc.project_rent(bytes, storage_tier, ttl);
            let restore = calc.project_restoration(bytes, proto_ver);
            let custom_rent = days.map(|d| (d, calc.project_rent_for_days(bytes, storage_tier, d)));

            match format.to_lowercase().as_str() {
                "json" => {
                    let payload = serde_json::json!({
                        "rent": proj,
                        "restoration": restore,
                        "custom_days": custom_rent.map(|(d, s)| serde_json::json!({"days": d, "stroops": s}))
                    });
                    println!("{}", serde_json::to_string_pretty(&payload)?);
                }
                "csv" => {
                    println!(
                        "entry_bytes,tier,target_ttl_ledgers,protocol,rent_30d_stroops,rent_90d_stroops,rent_365d_stroops,restore_total_stroops"
                    );
                    println!(
                        "{},{:?},{},{:?},{},{},{},{}",
                        proj.entry_bytes,
                        proj.tier,
                        proj.target_ttl_ledgers,
                        restore.protocol,
                        proj.rent_30_days_stroops,
                        proj.rent_90_days_stroops,
                        proj.rent_365_days_stroops,
                        restore.total_fee_stroops
                    );
                }
                _ => {
                    println!(
                        "{}",
                        "=== Soroban Storage Rent Projection ===".bold().cyan()
                    );
                    println!("  Entry Size:          {} bytes", proj.entry_bytes);
                    println!("  Storage Tier:        {:?}", proj.tier);
                    println!("  Target TTL:          {} ledgers", proj.target_ttl_ledgers);
                    println!();
                    println!("  Estimated Retention Rent:");
                    println!(
                        "   • 30 Days:          {} stroops ({:.6} XLM)",
                        proj.rent_30_days_stroops.to_string().yellow(),
                        stroops_to_xlm(proj.rent_30_days_stroops)
                    );
                    println!(
                        "   • 90 Days:          {} stroops ({:.6} XLM)",
                        proj.rent_90_days_stroops.to_string().yellow(),
                        stroops_to_xlm(proj.rent_90_days_stroops)
                    );
                    println!(
                        "   • 365 Days:         {} stroops ({:.6} XLM)",
                        proj.rent_365_days_stroops.to_string().yellow(),
                        stroops_to_xlm(proj.rent_365_days_stroops)
                    );
                    if let Some((custom_days, custom_stroops)) = custom_rent {
                        println!(
                            "   • {} Days (Custom):  {} stroops ({:.6} XLM)",
                            custom_days,
                            custom_stroops.to_string().cyan().bold(),
                            stroops_to_xlm(custom_stroops)
                        );
                    }
                    println!();
                    println!(
                        "{}",
                        "=== State Archival Restoration Cost ===".bold().cyan()
                    );
                    println!("  Protocol Version:    {:?}", restore.protocol);
                    println!(
                        "  Base Restore Fee:    {} stroops",
                        restore.base_restore_fee_stroops
                    );
                    println!(
                        "  Byte-Dependent Fee:  {} stroops",
                        restore.byte_fee_stroops
                    );
                    println!(
                        "  Total Restoration:   {} stroops ({:.6} XLM)",
                        restore.total_fee_stroops.to_string().green().bold(),
                        stroops_to_xlm(restore.total_fee_stroops)
                    );
                }
            }
        }

        Commands::Run {
            scenario,
            metrics: metrics_file,
            output,
            format,
            record,
            history,
            no_fail_on_budget,
            export_testkit_baseline,
        } => {
            let content = std::fs::read_to_string(&scenario)?;
            let sc = BenchmarkScenario::from_toml(&content)?;

            let ingested = if let Some(m_path) = metrics_file {
                let raw = std::fs::read_to_string(&m_path)?;
                Some(IngestedMetrics::parse(&raw)?)
            } else {
                None
            };

            let matched_steps: Option<Vec<Option<BenchmarkMetrics>>> =
                ingested.as_ref().map(|ing| ing.match_scenario_steps(&sc));

            let mode_tag = match &ingested {
                Some(ing) => format!("[MEASURED: {:?}]", ing.format).green().bold(),
                None => "[MODELED]".cyan().bold(),
            };

            println!(
                "{} {}",
                format!("Executing scenario: {}", sc.name).bold().green(),
                mode_tag
            );
            println!("Description: {}", sc.description);
            println!();

            let mut all_metrics = Vec::new();
            let mut failed_steps = Vec::new();

            for (idx, step) in sc.steps.iter().enumerate() {
                println!(
                    "Running step: {} (method: `{}`, {} iterations)...",
                    step.name.bold(),
                    step.contract_method.cyan(),
                    step.iterations
                );

                let metrics = matched_steps
                    .as_ref()
                    .and_then(|list| list.get(idx))
                    .and_then(|opt| opt.clone())
                    .unwrap_or_else(|| step.modeled_metrics());

                let result = StepResult::evaluate(step, metrics);

                println!("  CPU Instructions: {}", result.metrics.cpu_instructions);
                println!("  Memory:           {} bytes", result.metrics.memory_bytes);
                println!(
                    "  Fee:              {} stroops",
                    result.metrics.estimated_fee_stroops
                );
                if result.passed {
                    println!("  Status:           {}", "PASS".green().bold());
                } else {
                    println!("  Status:           {}", "FAIL".red().bold());
                    if let Some(note) = &result.notes {
                        println!("  Breach:           {}", note.red());
                        failed_steps.push(format!("{}: {}", step.name, note));
                    }
                }
                println!();

                all_metrics.push(result.metrics);
            }

            if record {
                let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                let git_ref = detect_git_ref(&cwd);
                let mut hist = BenchmarkHistoryStore::load_or_init(&history)
                    .map_err(|e| anyhow::anyhow!("{}", e))?;
                hist.record_and_save(&history, &sc.name, &git_ref, &all_metrics)
                    .map_err(|e| anyhow::anyhow!("{}", e))?;
                println!(
                    "✔ Recorded benchmark run (ref `{}`) to `{}`",
                    git_ref.cyan(),
                    history.display()
                );
            }

            if format.eq_ignore_ascii_case("html") {
                let html = BenchmarkHtmlReporter::render(&sc, &all_metrics);
                if let Some(out_path) = output {
                    std::fs::write(&out_path, html)?;
                    println!(
                        "✔ Interactive HTML report saved to: {}",
                        out_path.display().to_string().bold()
                    );
                } else {
                    println!("{}", html);
                }
            } else if let Some(out_path) = output {
                let serialized = serde_json::to_string_pretty(&all_metrics)?;
                std::fs::write(&out_path, serialized)?;
                println!(
                    "✔ Benchmark results saved to: {}",
                    out_path.display().to_string().bold()
                );
            }

            if let Some(tk_path) = export_testkit_baseline {
                let dataset = IngestedMetrics::from_scenario_run(&sc, &all_metrics);
                if let Some(parent) = tk_path.parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent)?;
                    }
                }
                std::fs::write(&tk_path, dataset.to_testkit_baseline_json())?;
                println!(
                    "✔ Exported soroban-testkit budget.json baseline to: {}",
                    tk_path.display().to_string().bold()
                );
            }

            if !failed_steps.is_empty() && !no_fail_on_budget {
                anyhow::bail!(
                    "Benchmark budget check failed for {} step(s): {}",
                    failed_steps.len(),
                    failed_steps.join(" | ")
                );
            }
        }

        Commands::Profile {
            scenario,
            trace,
            format,
        } => {
            let content = std::fs::read_to_string(&scenario)?;
            let sc = BenchmarkScenario::from_toml(&content)?;

            let external_traces: Option<Vec<ContractGasNode>> = if let Some(trace_path) = trace {
                let raw = std::fs::read_to_string(&trace_path)?;
                Some(parse_trace_nodes(&raw)?)
            } else {
                None
            };

            let trees: Vec<(String, ContractGasNode)> = sc
                .steps
                .iter()
                .enumerate()
                .map(|(idx, step)| {
                    let root = external_traces
                        .as_ref()
                        .and_then(|nodes| nodes.get(idx))
                        .cloned()
                        .unwrap_or_else(|| step.build_profile_tree());
                    (step.name.clone(), root)
                })
                .collect();

            match format.to_lowercase().as_str() {
                "folded" => {
                    for (_, root) in &trees {
                        println!("{}", root.to_folded_stacks());
                    }
                }
                "mermaid" => {
                    for (name, root) in &trees {
                        println!("%% Step: {name}");
                        println!("{}", root.to_mermaid());
                    }
                }
                "json" => {
                    println!("{}", serde_json::to_string_pretty(&trees)?);
                }
                _ => {
                    println!(
                        "{}",
                        format!("Profiling Cross-Contract Gas Attribution: {}", sc.name)
                            .bold()
                            .magenta()
                    );
                    println!();

                    for (step_name, root) in &trees {
                        println!("Execution Tree for Step `{}`:", step_name.bold());

                        let total_cpu = root.total_cpu();
                        print_gas_node(root, total_cpu);
                        println!("  Cumulative CPU:   {} instructions", total_cpu);

                        let detector = HotLoopDetector::default();
                        let hotspots = detector.detect_hotspots(root);
                        if !hotspots.is_empty() {
                            println!();
                            println!(
                                "{}",
                                "  === Instruction Heatmap & Hot-Loop Analysis ==="
                                    .bold()
                                    .cyan()
                            );
                            for spot in hotspots {
                                let bar = HotLoopDetector::render_heatmap_bar(
                                    spot.percentage_of_total,
                                    16,
                                );
                                let alert = if spot.is_hot_loop {
                                    " [HOT LOOP ALERT]".red().bold()
                                } else {
                                    "".normal()
                                };
                                println!(
                                    "    {} {}::{} {} ({} CPU)",
                                    bar.yellow(),
                                    spot.contract_id.bold(),
                                    spot.method.cyan(),
                                    alert,
                                    spot.cpu_instructions
                                );
                            }
                        }
                        println!();
                    }
                }
            }
        }

        Commands::Simulate {
            scenario,
            multiplier,
            concurrency,
            format,
        } => {
            let content = std::fs::read_to_string(&scenario)?;
            let sc = BenchmarkScenario::from_toml(&content)?;

            let profile = NetworkCongestionProfile {
                fee_multiplier: multiplier,
                concurrency_level: concurrency,
                contention_probability: 0.08,
            };

            let mut results = Vec::new();
            for step in &sc.steps {
                let single_iter_metrics = BenchmarkMetrics {
                    cpu_instructions: step.base_cpu_per_iter.unwrap_or(250_000),
                    memory_bytes: step.base_mem_per_iter.unwrap_or(12_000),
                    ledger_read_entries: 4,
                    ledger_write_entries: 2,
                    ledger_read_bytes: 256,
                    ledger_write_bytes: 128,
                    estimated_fee_stroops: 10_000,
                };
                let outcome = profile.simulate(&single_iter_metrics, step.iterations);
                results.push((step.name.clone(), outcome));
            }

            match format.to_lowercase().as_str() {
                "json" => {
                    let payload: Vec<_> = results
                        .iter()
                        .map(|(step, outcome)| {
                            serde_json::json!({
                                "step": step,
                                "outcome": outcome
                            })
                        })
                        .collect();
                    println!("{}", serde_json::to_string_pretty(&payload)?);
                }
                "csv" => {
                    println!(
                        "step,total_tx,successful_tx,contested_tx,average_fee_stroops,peak_cpu"
                    );
                    for (step, o) in &results {
                        println!(
                            "{},{},{},{},{},{}",
                            step,
                            o.total_transactions,
                            o.successful_transactions,
                            o.contested_transactions,
                            o.average_fee_stroops,
                            o.peak_cpu_instructions
                        );
                    }
                }
                _ => {
                    println!(
                        "{}",
                        format!("Simulating Scenario under Load: {}", sc.name)
                            .bold()
                            .magenta()
                    );
                    println!("  Fee Surge Multiplier: {:.1}x", profile.fee_multiplier);
                    println!("  Concurrent Callers:   {}", profile.concurrency_level);
                    println!();

                    for (step_name, outcome) in &results {
                        println!("Step `{}`:", step_name.bold());
                        println!("  Total Transactions:       {}", outcome.total_transactions);
                        println!(
                            "  Successful:               {}",
                            outcome.successful_transactions.to_string().green()
                        );
                        println!(
                            "  Contested/Delayed:        {}",
                            outcome.contested_transactions.to_string().yellow()
                        );
                        println!(
                            "  Average Surge Fee:        {} stroops",
                            outcome.average_fee_stroops
                        );
                        println!(
                            "  Peak Simulated CPU:       {}",
                            outcome.peak_cpu_instructions
                        );
                        println!();
                    }
                }
            }
        }

        Commands::Diff {
            baseline,
            current,
            threshold,
            format,
            per_step,
            scenario,
        } => {
            let b_content = std::fs::read_to_string(&baseline)?;
            let c_content = std::fs::read_to_string(&current)?;

            let b_ingested = IngestedMetrics::parse(&b_content)?;
            let c_ingested = IngestedMetrics::parse(&c_content)?;

            let loaded_scenario = if let Some(sc_path) = scenario {
                let raw = std::fs::read_to_string(&sc_path)?;
                Some(BenchmarkScenario::from_toml(&raw)?)
            } else {
                None
            };

            if per_step || format.eq_ignore_ascii_case("html") {
                let report = PerStepDiffReport::compare(
                    &b_ingested,
                    &c_ingested,
                    threshold,
                    loaded_scenario.as_ref(),
                );

                match format.to_lowercase().as_str() {
                    "json" => println!("{}", serde_json::to_string_pretty(&report)?),
                    "markdown" | "pr-comment" => println!("{}", report.render_markdown()),
                    "html" => println!("{}", BenchmarkHtmlReporter::render_diff(&report)),
                    _ => {
                        println!(
                            "{}",
                            "=== Per-Step Gas Regression Comparison ===".bold().cyan()
                        );
                        for row in &report.rows {
                            match &row.diff {
                                Some(d) => {
                                    let badge = if row.regressed {
                                        "[REGRESSION]".red().bold()
                                    } else {
                                        "[PASS]".green().bold()
                                    };
                                    println!(
                                        "  {} `{}`  CPU: {:+.2}%  Mem: {:+.2}%",
                                        badge, row.name, d.cpu_instructions_pct, d.memory_bytes_pct
                                    );
                                }
                                None if row.baseline.is_none() => {
                                    println!("  {} `{}`", "[ADDED]".cyan(), row.name);
                                }
                                None => {
                                    println!("  {} `{}`", "[REMOVED]".dimmed(), row.name);
                                }
                            }
                        }
                        println!(
                            "\n  Aggregate: CPU {:+.2}%, Mem {:+.2}%",
                            report.aggregate_diff.cpu_instructions_pct,
                            report.aggregate_diff.memory_bytes_pct
                        );
                    }
                }

                if report.has_regressions {
                    anyhow::bail!(
                        "Per-step gas regression exceeded threshold of {:.1}%.",
                        threshold
                    );
                }
                return Ok(());
            }

            let b_metrics = b_ingested.to_aggregate();
            let c_metrics = c_ingested.to_aggregate();
            let diff = c_metrics.diff(&b_metrics);
            let exceeds = diff.exceeds_threshold(threshold);

            match format.to_lowercase().as_str() {
                "json" => {
                    let payload = serde_json::json!({
                        "threshold_pct": threshold,
                        "baseline": b_metrics,
                        "current": c_metrics,
                        "diff": diff,
                        "exceeds_threshold": exceeds
                    });
                    println!("{}", serde_json::to_string_pretty(&payload)?);
                }
                "markdown" | "pr-comment" => {
                    println!("## 📊 Soroban Gas Regression Gate Report\n");
                    println!("| Resource Metric | Baseline | Current | Drift (%) | Status |");
                    println!("|---|---|---|---|---|");
                    println!(
                        "| CPU Instructions | {} | {} | {:+.2}% | {} |",
                        b_metrics.cpu_instructions,
                        c_metrics.cpu_instructions,
                        diff.cpu_instructions_pct,
                        if diff.cpu_instructions_pct > threshold {
                            "❌ REGRESSION"
                        } else {
                            "✅ PASS"
                        }
                    );
                    println!(
                        "| Memory Allocated | {} B | {} B | {:+.2}% | {} |",
                        b_metrics.memory_bytes,
                        c_metrics.memory_bytes,
                        diff.memory_bytes_pct,
                        if diff.memory_bytes_pct > threshold {
                            "❌ REGRESSION"
                        } else {
                            "✅ PASS"
                        }
                    );
                    println!(
                        "| Ledger Read Bytes | {} B | {} B | {:+.2}% | {} |",
                        b_metrics.ledger_read_bytes,
                        c_metrics.ledger_read_bytes,
                        diff.read_bytes_pct,
                        if diff.read_bytes_pct > threshold {
                            "❌ REGRESSION"
                        } else {
                            "✅ PASS"
                        }
                    );
                    println!(
                        "| Ledger Write Bytes | {} B | {} B | {:+.2}% | {} |",
                        b_metrics.ledger_write_bytes,
                        c_metrics.ledger_write_bytes,
                        diff.write_bytes_pct,
                        if diff.write_bytes_pct > threshold {
                            "❌ REGRESSION"
                        } else {
                            "✅ PASS"
                        }
                    );
                    println!();
                    if exceeds {
                        println!(
                            "> ⚠️ **Warning:** Resource regression exceeded the configured threshold of `{:.1}%`.",
                            threshold
                        );
                    } else {
                        println!(
                            "> ✅ **All clear:** Performance metrics remain within the `{:.1}%` budget tolerance.",
                            threshold
                        );
                    }
                }
                _ => {
                    println!("{}", "=== Gas Regression Comparison ===".bold().cyan());
                    println!("  CPU Instructions: {:+.2}%", diff.cpu_instructions_pct);
                    println!("  Memory Bytes:     {:+.2}%", diff.memory_bytes_pct);
                    println!("  Read Bytes:       {:+.2}%", diff.read_bytes_pct);
                    println!("  Write Bytes:      {:+.2}%", diff.write_bytes_pct);
                    println!();
                }
            }

            if exceeds {
                anyhow::bail!(
                    "Gas regression exceeded threshold of {:.1}% (CPU: {:+.2}%, Mem: {:+.2}%)",
                    threshold,
                    diff.cpu_instructions_pct,
                    diff.memory_bytes_pct
                );
            } else if format.eq_ignore_ascii_case("text") {
                println!(
                    "{}",
                    format!(
                        "✔ Performance metrics are within the {:.1}% regression tolerance.",
                        threshold
                    )
                    .green()
                    .bold()
                );
            }
        }

        Commands::ExportTestkit { scenario, output } => {
            let content = std::fs::read_to_string(&scenario)?;
            let sc = BenchmarkScenario::from_toml(&content)?;

            let mut code = String::new();
            code.push_str("//! Auto-generated by `soroban-bench export-testkit`\n");
            code.push_str(
                "//! Enforces scenario CPU and memory ceilings with `soroban-testkit-core`.\n\n",
            );
            code.push_str("#![cfg(test)]\n\n");
            code.push_str("use soroban_sdk::Env;\n");
            code.push_str("use soroban_testkit_core::budget::{BudgetGuard, BudgetSnapshot};\n\n");
            code.push_str(&format!("// Scenario: {} — {}\n", sc.name, sc.description));
            code.push_str("#[test]\n");
            code.push_str("fn test_scenario_budget_invariants() {\n");
            code.push_str("    let env = Env::default();\n\n");
            for step in &sc.steps {
                let guard_ident = step
                    .name
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect::<String>();
                code.push_str(&format!(
                    "    // Step: {} ({} iterations on `{}`)\n",
                    step.name, step.iterations, step.contract_method
                ));
                code.push_str(&format!(
                    "    let guard_{guard_ident} = BudgetGuard::new(\"{}\")",
                    step.name
                ));
                if let Some(max_cpu) = step.expected_max_cpu {
                    code.push_str(&format!("\n        .cpu_ceiling({max_cpu})"));
                }
                if let Some(max_mem) = step.expected_max_mem {
                    code.push_str(&format!("\n        .mem_ceiling({max_mem})"));
                }
                code.push_str(";\n");
                code.push_str(&format!(
                    "    // Invoke your contract method via `guard_{guard_ident}.run(&env, || client.{}(...))`\n",
                    step.contract_method
                ));
                code.push_str(&format!(
                    "    let snapshot_{guard_ident} = BudgetSnapshot::capture(&env.cost_estimate().budget());\n"
                ));
                code.push_str(&format!(
                    "    guard_{guard_ident}.assert_within(&snapshot_{guard_ident});\n\n"
                ));
            }
            code.push_str("}\n");

            if let Some(parent) = output.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)?;
                }
            }
            std::fs::write(&output, code)?;
            println!(
                "{}",
                format!(
                    "✔ Exported soroban-testkit harness to `{}`",
                    output.display()
                )
                .green()
                .bold()
            );
        }

        Commands::History {
            scenario,
            store,
            limit,
            prune,
            alert_threshold,
            format,
        } => {
            let mut hist = BenchmarkHistoryStore::load_or_init(&store)
                .map_err(|e| anyhow::anyhow!("{}", e))?;

            if let Some(keep_last) = prune {
                let dropped = hist
                    .prune_and_save(&store, &scenario, keep_last)
                    .map_err(|e| anyhow::anyhow!("{}", e))?;
                if format.eq_ignore_ascii_case("text") {
                    println!(
                        "✔ Pruned {} older record(s) for `{}` (kept latest {}).",
                        dropped, scenario, keep_last
                    );
                }
            }

            let trend = hist.analyze_scenario(&scenario, limit, alert_threshold);

            match format.to_lowercase().as_str() {
                "json" => println!("{}", serde_json::to_string_pretty(&trend)?),
                "csv" => print!("{}", trend.render_csv()),
                _ => {
                    println!(
                        "{}",
                        format!("=== Performance Trend History: `{}` ===", scenario)
                            .bold()
                            .cyan()
                    );
                    if trend.entries.is_empty() {
                        println!(
                            "No historical runs recorded for scenario `{}` in `{}`.",
                            scenario,
                            store.display()
                        );
                    } else {
                        println!("  Historical runs shown: {}", trend.entries.len());
                        println!("  CPU Sparkline:         {}", trend.cpu_sparkline.yellow());
                        println!("  Memory Sparkline:      {}", trend.memory_sparkline.cyan());
                        if trend.regression_count > 0 {
                            println!(
                                "  Regression Alerts:     {}",
                                format!(
                                    "{} jump(s) exceeded +{:.1}%",
                                    trend.regression_count, trend.alert_threshold_pct
                                )
                                .red()
                                .bold()
                            );
                        }
                        println!();
                        println!(
                            "  {:<22} {:<10} {:<14} {:<10} {:<14} {:<10}",
                            "TIMESTAMP", "GIT REF", "TOTAL CPU", "CPU Δ%", "TOTAL MEM", "ALERT"
                        );
                        println!("  {}", "-".repeat(84));
                        for e in &trend.entries {
                            let cpu_d = e
                                .cpu_delta_pct
                                .map(|d| format!("{d:+.2}%"))
                                .unwrap_or_else(|| "—".to_string());
                            let flag = if e.is_regression {
                                "SPIKE!".red().bold()
                            } else {
                                "ok".green()
                            };
                            println!(
                                "  {:<22} {:<10} {:<14} {:<10} {:<14} {}",
                                e.timestamp,
                                e.git_ref,
                                e.total_cpu,
                                cpu_d,
                                format!("{} B", e.total_memory),
                                flag
                            );
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_bench_core::build_synthetic_soroban_wasm;

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    #[test]
    fn test_cli_validate_all_example_scenarios() {
        for name in [
            "liquidity_pool.toml",
            "governance_timelock.toml",
            "multisig_vault.toml",
        ] {
            let path = workspace_root().join("examples/scenarios").join(name);
            let cli = Cli::try_parse_from([
                "soroban-bench",
                "validate",
                path.to_str().unwrap(),
                "--format",
                "json",
            ])
            .unwrap();
            run_cli(cli).unwrap_or_else(|e| panic!("scenario {name} should validate: {e}"));
        }
    }

    #[test]
    fn test_cli_wasm_subcommand_passes_and_enforces_limit() {
        let wasm_bytes = build_synthetic_soroban_wasm(
            &["initialize", "swap", "deposit"],
            &[("l", "put_contract_data"), ("a", "require_auth")],
            &[0x03, 0x40, 0x10, 0x00, 0x0b],
            23,
        );
        let wasm_path = std::env::temp_dir().join("soroban_bench_cli_test_contract.wasm");
        std::fs::write(&wasm_path, &wasm_bytes).unwrap();

        for fmt in ["text", "markdown", "json"] {
            let cli = Cli::try_parse_from([
                "soroban-bench",
                "wasm",
                wasm_path.to_str().unwrap(),
                "--protocol",
                "23",
                "--format",
                fmt,
            ])
            .unwrap();
            run_cli(cli).unwrap_or_else(|e| panic!("wasm format {fmt} should pass: {e}"));
        }

        // Tiny limit should trigger failure
        let cli_fail = Cli::try_parse_from([
            "soroban-bench",
            "wasm",
            wasm_path.to_str().unwrap(),
            "--max-bytes",
            "32",
        ])
        .unwrap();
        assert!(run_cli(cli_fail).is_err());

        let _ = std::fs::remove_file(wasm_path);
    }

    #[test]
    fn test_cli_fuzz_subcommand() {
        let scenario = workspace_root().join("examples/scenarios/liquidity_pool.toml");
        for fmt in ["text", "json"] {
            let cli = Cli::try_parse_from([
                "soroban-bench",
                "fuzz",
                scenario.to_str().unwrap(),
                "--samples",
                "100",
                "--seed",
                "99",
                "--distribution",
                "heavy-tail",
                "--format",
                fmt,
            ])
            .unwrap();
            run_cli(cli).expect("fuzz subcommand should succeed");
        }
    }

    #[test]
    fn test_cli_run_all_example_scenarios_pass_budget() {
        for name in [
            "liquidity_pool.toml",
            "governance_timelock.toml",
            "multisig_vault.toml",
        ] {
            let path = workspace_root().join("examples/scenarios").join(name);
            let cli =
                Cli::try_parse_from(["soroban-bench", "run", path.to_str().unwrap()]).unwrap();
            run_cli(cli).unwrap_or_else(|e| panic!("scenario {name} should pass: {e}"));
        }
    }

    #[test]
    fn test_cli_run_with_real_testkit_budget_json() {
        let scenario = workspace_root().join("examples/scenarios/liquidity_pool.toml");
        let budget = workspace_root().join("examples/testkit_amm_budget.json");
        let cli = Cli::try_parse_from([
            "soroban-bench",
            "run",
            scenario.to_str().unwrap(),
            "--metrics",
            budget.to_str().unwrap(),
        ])
        .unwrap();
        run_cli(cli).expect("run with soroban-testkit budget.json should succeed");
    }

    #[test]
    fn test_cli_run_detects_measured_budget_breach() {
        let scenario = workspace_root().join("examples/scenarios/multisig_vault.toml");
        let metrics_path = std::env::temp_dir().join("soroban_bench_breach_metrics.json");
        let excessive = vec![BenchmarkMetrics {
            cpu_instructions: 999_999_999,
            memory_bytes: 99_999_999,
            ..Default::default()
        }];
        std::fs::write(&metrics_path, serde_json::to_string(&excessive).unwrap()).unwrap();

        let cli = Cli::try_parse_from([
            "soroban-bench",
            "run",
            scenario.to_str().unwrap(),
            "--metrics",
            metrics_path.to_str().unwrap(),
        ])
        .unwrap();
        assert!(run_cli(cli).is_err(), "budget breach must fail run");

        let cli_no_fail = Cli::try_parse_from([
            "soroban-bench",
            "run",
            scenario.to_str().unwrap(),
            "--metrics",
            metrics_path.to_str().unwrap(),
            "--no-fail-on-budget",
        ])
        .unwrap();
        run_cli(cli_no_fail).expect("--no-fail-on-budget should allow reporting breaches");
        let _ = std::fs::remove_file(metrics_path);
    }

    #[test]
    fn test_cli_run_record_history_prune_and_formats() {
        let scenario = workspace_root().join("examples/scenarios/governance_timelock.toml");
        let hist_path = std::env::temp_dir().join("soroban_bench_cli_history_test_v7.json");
        let _ = std::fs::remove_file(&hist_path);

        for _ in 0..3 {
            let cli_run = Cli::try_parse_from([
                "soroban-bench",
                "run",
                scenario.to_str().unwrap(),
                "--record",
                "--history",
                hist_path.to_str().unwrap(),
            ])
            .unwrap();
            run_cli(cli_run).expect("recorded run should succeed");
        }

        for fmt in ["text", "json", "csv"] {
            let cli_hist = Cli::try_parse_from([
                "soroban-bench",
                "history",
                "governance-timelock-lifecycle",
                "--store",
                hist_path.to_str().unwrap(),
                "--limit",
                "2",
                "--format",
                fmt,
            ])
            .unwrap();
            run_cli(cli_hist).expect("history query should succeed");
        }

        let cli_prune = Cli::try_parse_from([
            "soroban-bench",
            "history",
            "governance-timelock-lifecycle",
            "--store",
            hist_path.to_str().unwrap(),
            "--prune",
            "1",
        ])
        .unwrap();
        run_cli(cli_prune).expect("history prune should succeed");

        let store = BenchmarkHistoryStore::load_or_init(&hist_path).unwrap();
        assert_eq!(
            store.query_scenario("governance-timelock-lifecycle").len(),
            1
        );
        let _ = std::fs::remove_file(hist_path);
    }

    #[test]
    fn test_cli_profile_all_formats() {
        let scenario = workspace_root().join("examples/scenarios/liquidity_pool.toml");
        for fmt in ["text", "mermaid", "folded", "json"] {
            let cli = Cli::try_parse_from([
                "soroban-bench",
                "profile",
                scenario.to_str().unwrap(),
                "--format",
                fmt,
            ])
            .unwrap();
            run_cli(cli).unwrap_or_else(|e| panic!("profile format {fmt} should succeed: {e}"));
        }
    }

    #[test]
    fn test_cli_rent_single_and_portfolio_formats() {
        let portfolio = workspace_root().join("examples/storage_portfolio.toml");
        for fmt in ["text", "json", "csv"] {
            let cli_single = Cli::try_parse_from([
                "soroban-bench",
                "rent",
                "--bytes",
                "2048",
                "--tier",
                "persistent",
                "--protocol",
                "23",
                "--format",
                fmt,
            ])
            .unwrap();
            run_cli(cli_single).expect("single rent should succeed");

            let cli_port = Cli::try_parse_from([
                "soroban-bench",
                "rent",
                "--portfolio",
                portfolio.to_str().unwrap(),
                "--protocol",
                "23",
                "--format",
                fmt,
            ])
            .unwrap();
            run_cli(cli_port).expect("portfolio rent should succeed");
        }
    }

    #[test]
    fn test_cli_diff_per_step_on_testkit_budget_json() {
        let base = workspace_root().join("examples/testkit_amm_budget.json");
        let regressed = std::env::temp_dir().join("soroban_bench_testkit_regressed.json");
        std::fs::write(
            &regressed,
            r#"{"version":1,"cases":{"deposit":{"cpu_insns":369518,"mem_bytes":66813},"swap":{"cpu_insns":340000,"mem_bytes":52000}}}"#,
        )
        .unwrap();

        let cli_fail = Cli::try_parse_from([
            "soroban-bench",
            "diff",
            "--baseline",
            base.to_str().unwrap(),
            "--current",
            regressed.to_str().unwrap(),
            "--per-step",
            "--threshold",
            "5.0",
            "--format",
            "markdown",
        ])
        .unwrap();
        assert!(
            run_cli(cli_fail).is_err(),
            "per-step diff must catch single-case regression in soroban-testkit budget.json"
        );

        let _ = std::fs::remove_file(regressed);
    }

    #[test]
    fn test_cli_export_testkit_uses_real_api() {
        let scenario = workspace_root().join("examples/scenarios/multisig_vault.toml");
        let out = std::env::temp_dir().join("soroban_bench_cli_export_v7.rs");
        let cli = Cli::try_parse_from([
            "soroban-bench",
            "export-testkit",
            scenario.to_str().unwrap(),
            "--output",
            out.to_str().unwrap(),
        ])
        .unwrap();
        run_cli(cli).expect("export-testkit should succeed");

        let code = std::fs::read_to_string(&out).unwrap();
        assert!(code.contains("use soroban_testkit_core::budget::{BudgetGuard, BudgetSnapshot};"));
        assert!(code.contains("BudgetGuard::new"));
        assert!(code.contains("BudgetSnapshot::capture(&env.cost_estimate().budget())"));
        let _ = std::fs::remove_file(out);
    }

    #[test]
    fn test_cli_init_scaffolds_valid_templates() {
        for tmpl in ["amm", "escrow", "token"] {
            let dir = std::env::temp_dir().join(format!("soroban_bench_init_{tmpl}"));
            let _ = std::fs::remove_dir_all(&dir);

            let cli = Cli::try_parse_from([
                "soroban-bench",
                "init",
                "--template",
                tmpl,
                "--dir",
                dir.to_str().unwrap(),
            ])
            .unwrap();
            run_cli(cli).unwrap_or_else(|e| panic!("init {tmpl} should succeed: {e}"));

            let sc_raw = std::fs::read_to_string(dir.join("scenario.toml")).unwrap();
            let sc = BenchmarkScenario::from_toml(&sc_raw).unwrap();
            assert!(sc.validate().valid, "template {tmpl} must pass validate()");

            let port_raw = std::fs::read_to_string(dir.join("storage_portfolio.toml")).unwrap();
            StoragePortfolio::parse(&port_raw).expect("scaffolded portfolio must parse");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn test_cli_wasm_diff_and_rent_optimize_and_html_diff() {
        let old_p = std::env::temp_dir().join("soroban_bench_old.wasm");
        let new_p = std::env::temp_dir().join("soroban_bench_new.wasm");
        std::fs::write(
            &old_p,
            build_synthetic_soroban_wasm(&["swap"], &[("l", "get")], &[0x0b], 23),
        )
        .unwrap();
        std::fs::write(
            &new_p,
            build_synthetic_soroban_wasm(
                &["swap", "flash"],
                &[("l", "get"), ("a", "auth")],
                &[0x03, 0x40, 0x10, 0x00, 0x0b],
                23,
            ),
        )
        .unwrap();

        let cli_wd = Cli::try_parse_from([
            "soroban-bench",
            "wasm-diff",
            "--baseline",
            old_p.to_str().unwrap(),
            "--current",
            new_p.to_str().unwrap(),
            "--format",
            "markdown",
        ])
        .unwrap();
        run_cli(cli_wd).expect("wasm-diff should succeed");

        let cli_opt = Cli::try_parse_from([
            "soroban-bench",
            "rent",
            "--bytes",
            "2048",
            "--tier",
            "persistent",
            "--protocol",
            "23",
            "--optimize",
            "--horizon-days",
            "365",
        ])
        .unwrap();
        run_cli(cli_opt).expect("rent --optimize should succeed");

        let budget = workspace_root().join("examples/testkit_amm_budget.json");
        let cli_html = Cli::try_parse_from([
            "soroban-bench",
            "diff",
            "--baseline",
            budget.to_str().unwrap(),
            "--current",
            budget.to_str().unwrap(),
            "--per-step",
            "--format",
            "html",
        ])
        .unwrap();
        run_cli(cli_html).expect("diff --format html should succeed");

        let _ = std::fs::remove_file(old_p);
        let _ = std::fs::remove_file(new_p);
    }
}
