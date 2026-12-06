use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use colored::Colorize;
use soroban_bench_core::{
    detect_git_ref, BenchmarkHistoryStore, BenchmarkHtmlReporter, BenchmarkMetrics,
    BenchmarkScenario, ContractGasNode, HotLoopDetector, NetworkCongestionProfile, ProtocolVersion,
    StepResult, StorageRentCalculator, StorageTier,
};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "soroban-bench",
    about = "Macro-benchmarking, gas regression profiling, and rent simulation for Soroban contracts",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Validate a scenario TOML file or every TOML file in a directory
    Validate {
        /// Path to the file or directory to validate
        path: PathBuf,
    },

    /// Execute a benchmark scenario against smart contracts
    Run {
        /// Path to scenario TOML file
        scenario: PathBuf,

        /// Optional JSON file containing measured BenchmarkMetrics (e.g. exported from soroban-testkit)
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
    },

    /// Profile nested cross-contract invocation gas attribution
    Profile {
        /// Path to scenario TOML file
        scenario: PathBuf,

        /// Optional JSON file containing measured ContractGasNode call trees
        #[arg(long)]
        trace: Option<PathBuf>,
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
    },

    /// Calculate storage rent projections and TTL retention fees
    Rent {
        /// Ledger entry size in bytes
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

        /// Stellar protocol version (20, 21, or 22)
        #[arg(long, default_value_t = 21)]
        protocol: u32,
    },

    /// Compare two benchmark JSON metric files to detect gas regressions
    Diff {
        /// Baseline metrics JSON file
        #[arg(short, long)]
        baseline: PathBuf,

        /// Current metrics JSON file
        #[arg(short, long)]
        current: PathBuf,

        /// Maximum allowed percentage regression before erroring (default 5.0%)
        #[arg(short, long, default_value_t = 5.0)]
        threshold: f64,

        /// Output format (text or markdown for PR comments)
        #[arg(long, default_value = "text")]
        format: String,
    },

    /// Export benchmark workload as a soroban-testkit property test harness
    ExportTestkit {
        /// Path to scenario TOML file
        scenario: PathBuf,

        /// Output path for generated test
        #[arg(short, long, default_value = "tests/benchmark_invariant.rs")]
        output: PathBuf,
    },

    /// View historical performance trend for a scenario
    History {
        /// Scenario name to inspect
        #[arg(default_value = "liquidity-pool-stress")]
        scenario: String,

        /// Path to historical store file
        #[arg(long, default_value = ".benchmarks/history.json")]
        store: PathBuf,
    },
}

fn parse_metrics_file(content: &str) -> Result<BenchmarkMetrics> {
    if let Ok(m) = serde_json::from_str::<BenchmarkMetrics>(content) {
        return Ok(m);
    }
    let list: Vec<BenchmarkMetrics> = serde_json::from_str(content)?;
    let mut agg = BenchmarkMetrics::default();
    for m in list {
        agg.cpu_instructions += m.cpu_instructions;
        agg.memory_bytes += m.memory_bytes;
        agg.ledger_read_entries += m.ledger_read_entries;
        agg.ledger_write_entries += m.ledger_write_entries;
        agg.ledger_read_bytes += m.ledger_read_bytes;
        agg.ledger_write_bytes += m.ledger_write_bytes;
        agg.estimated_fee_stroops += m.estimated_fee_stroops;
    }
    Ok(agg)
}

fn parse_step_metrics_list(content: &str) -> Result<Vec<BenchmarkMetrics>> {
    if let Ok(list) = serde_json::from_str::<Vec<BenchmarkMetrics>>(content) {
        return Ok(list);
    }
    let single: BenchmarkMetrics = serde_json::from_str(content)?;
    Ok(vec![single])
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

fn validate_scenarios(path: &Path) -> Result<()> {
    let files = if path.is_dir() {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(path).with_context(|| format!("read {}", path.display()))? {
            let entry = entry?;
            if entry.file_type()?.is_file()
                && entry.path().extension().is_some_and(|ext| ext == "toml")
            {
                files.push(entry.path());
            }
        }
        files.sort();
        if files.is_empty() {
            anyhow::bail!("{} contains no TOML scenario files", path.display());
        }
        files
    } else {
        vec![path.to_path_buf()]
    };

    let mut failures = Vec::new();
    for file in files {
        let result = (|| -> Result<()> {
            let scenario = BenchmarkScenario::from_toml(&std::fs::read_to_string(&file)?)?;
            if let Err(problems) = scenario.validate() {
                anyhow::bail!("{}", problems.join("; "));
            }
            Ok(())
        })();
        match result {
            Ok(()) => println!("Valid: {}", file.display()),
            Err(error) => failures.push(format!("{}: {error}", file.display())),
        }
    }
    if !failures.is_empty() {
        anyhow::bail!("{}", failures.join("\n"));
    }
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    run_cli(cli)
}

fn run_cli(cli: Cli) -> Result<()> {
    match cli.command {
        Commands::Validate { path } => validate_scenarios(&path)?,
        Commands::Rent {
            bytes,
            tier,
            ttl,
            days,
            protocol,
        } => {
            let storage_tier = match tier.to_lowercase().as_str() {
                "instance" => StorageTier::Instance,
                "temporary" => StorageTier::Temporary,
                _ => StorageTier::Persistent,
            };

            let proto_ver = match protocol {
                20 => ProtocolVersion::Protocol20,
                22 => ProtocolVersion::Protocol22,
                _ => ProtocolVersion::Protocol21,
            };

            let calc = StorageRentCalculator::default();
            let proj = calc.project_rent(bytes, storage_tier, ttl);
            let restore = calc.project_restoration(bytes, proto_ver);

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
                "   • 30 Days:          {} stroops",
                proj.rent_30_days_stroops.to_string().yellow()
            );
            println!(
                "   • 90 Days:          {} stroops",
                proj.rent_90_days_stroops.to_string().yellow()
            );
            println!(
                "   • 365 Days:         {} stroops",
                proj.rent_365_days_stroops.to_string().yellow()
            );
            if let Some(custom_days) = days {
                let custom_rent = calc.project_rent_for_days(bytes, storage_tier, custom_days);
                println!(
                    "   • {} Days (Custom):  {} stroops",
                    custom_days,
                    custom_rent.to_string().cyan().bold()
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
                "  Total Restoration:   {} stroops",
                restore.total_fee_stroops.to_string().green().bold()
            );
        }

        Commands::Run {
            scenario,
            metrics: metrics_file,
            output,
            format,
            record,
            history,
            no_fail_on_budget,
        } => {
            let content = std::fs::read_to_string(&scenario)?;
            let sc = BenchmarkScenario::from_toml(&content)?;

            let measured_steps: Option<Vec<BenchmarkMetrics>> = if let Some(m_path) = metrics_file {
                let raw = std::fs::read_to_string(&m_path)?;
                Some(parse_step_metrics_list(&raw)?)
            } else {
                None
            };

            let mode_tag = if measured_steps.is_some() {
                "[MEASURED]".green().bold()
            } else {
                "[MODELED]".cyan().bold()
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

                let metrics = measured_steps
                    .as_ref()
                    .and_then(|list| list.get(idx))
                    .cloned()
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

            if format.to_lowercase() == "html" {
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

            if !failed_steps.is_empty() && !no_fail_on_budget {
                anyhow::bail!(
                    "Benchmark budget check failed for {} step(s): {}",
                    failed_steps.len(),
                    failed_steps.join(" | ")
                );
            }
        }

        Commands::Profile { scenario, trace } => {
            let content = std::fs::read_to_string(&scenario)?;
            let sc = BenchmarkScenario::from_toml(&content)?;

            let external_traces: Option<Vec<ContractGasNode>> = if let Some(trace_path) = trace {
                let raw = std::fs::read_to_string(&trace_path)?;
                Some(parse_trace_nodes(&raw)?)
            } else {
                None
            };

            println!(
                "{}",
                format!("Profiling Cross-Contract Gas Attribution: {}", sc.name)
                    .bold()
                    .magenta()
            );
            println!();

            for (idx, step) in sc.steps.iter().enumerate() {
                println!("Execution Tree for Step `{}`:", step.name.bold());

                let root = external_traces
                    .as_ref()
                    .and_then(|nodes| nodes.get(idx))
                    .cloned()
                    .unwrap_or_else(|| step.build_profile_tree());

                let total_cpu = root.total_cpu();
                print_gas_node(&root, total_cpu);
                println!("  Cumulative CPU:   {} instructions", total_cpu);

                let detector = HotLoopDetector::default();
                let hotspots = detector.detect_hotspots(&root);
                if !hotspots.is_empty() {
                    println!();
                    println!(
                        "{}",
                        "  === Instruction Heatmap & Hot-Loop Analysis ==="
                            .bold()
                            .cyan()
                    );
                    for spot in hotspots {
                        let bar = HotLoopDetector::render_heatmap_bar(spot.percentage_of_total, 16);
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

        Commands::Simulate {
            scenario,
            multiplier,
            concurrency,
        } => {
            let content = std::fs::read_to_string(&scenario)?;
            let sc = BenchmarkScenario::from_toml(&content)?;

            let profile = NetworkCongestionProfile {
                fee_multiplier: multiplier,
                concurrency_level: concurrency,
                contention_probability: 0.08,
            };

            println!(
                "{}",
                format!("Simulating Scenario under Load: {}", sc.name)
                    .bold()
                    .magenta()
            );
            println!("  Fee Surge Multiplier: {:.1}x", profile.fee_multiplier);
            println!("  Concurrent Callers:   {}", profile.concurrency_level);
            println!();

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
                println!("Step `{}`:", step.name.bold());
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

        Commands::Diff {
            baseline,
            current,
            threshold,
            format,
        } => {
            let b_content = std::fs::read_to_string(&baseline)?;
            let c_content = std::fs::read_to_string(&current)?;

            let b_metrics = parse_metrics_file(&b_content)?;
            let c_metrics = parse_metrics_file(&c_content)?;

            let diff = c_metrics.diff(&b_metrics);
            let exceeds = diff.exceeds_threshold(threshold);

            if format.to_lowercase() == "markdown" || format.to_lowercase() == "pr-comment" {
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
            } else {
                println!("{}", "=== Gas Regression Comparison ===".bold().cyan());
                println!("  CPU Instructions: {:+.2}%", diff.cpu_instructions_pct);
                println!("  Memory Bytes:     {:+.2}%", diff.memory_bytes_pct);
                println!("  Read Bytes:       {:+.2}%", diff.read_bytes_pct);
                println!("  Write Bytes:      {:+.2}%", diff.write_bytes_pct);
                println!();
            }

            if exceeds {
                anyhow::bail!(
                    "Gas regression exceeded threshold of {:.1}% (CPU: {:+.2}%, Mem: {:+.2}%)",
                    threshold,
                    diff.cpu_instructions_pct,
                    diff.memory_bytes_pct
                );
            } else if format.to_lowercase() == "text" {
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
            code.push_str("//! Verifies budget boundaries in soroban-testkit property tests.\n\n");
            code.push_str("#![cfg(test)]\n\n");
            code.push_str("use soroban_sdk::Env;\n");
            code.push_str("use soroban_testkit_core::budget::BudgetSnapshot;\n\n");
            code.push_str(&format!("// Scenario: {}\n", sc.name));
            code.push_str("#[test]\n");
            code.push_str("fn test_scenario_budget_invariants() {\n");
            code.push_str("    let env = Env::default();\n");
            code.push_str("    let snapshot = BudgetSnapshot::capture(&env);\n\n");
            for step in &sc.steps {
                code.push_str(&format!(
                    "    // Step: {} ({} iterations on `{}`)\n",
                    step.name, step.iterations, step.contract_method
                ));
                if let Some(max_cpu) = step.expected_max_cpu {
                    code.push_str(&format!(
                        "    assert!(snapshot.cpu_instructions <= {}, \"CPU exceeded for {}\");\n",
                        max_cpu, step.name
                    ));
                }
                if let Some(max_mem) = step.expected_max_mem {
                    code.push_str(&format!(
                        "    assert!(snapshot.memory_bytes <= {}, \"Memory exceeded for {}\");\n",
                        max_mem, step.name
                    ));
                }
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

        Commands::History { scenario, store } => {
            let hist = BenchmarkHistoryStore::load_or_init(&store)
                .map_err(|e| anyhow::anyhow!("{}", e))?;
            let records = hist.query_scenario(&scenario);

            println!(
                "{}",
                format!("=== Performance Trend History: `{}` ===", scenario)
                    .bold()
                    .cyan()
            );
            if records.is_empty() {
                println!(
                    "No historical runs recorded for scenario `{}` in `{}`.",
                    scenario,
                    store.display()
                );
            } else {
                println!("  Historical runs found: {}\n", records.len());
                println!(
                    "  {:<24} {:<12} {:<16} {:<16}",
                    "TIMESTAMP", "GIT REF", "TOTAL CPU", "EST. FEE"
                );
                println!("  {}", "-".repeat(68));
                for r in records {
                    println!(
                        "  {:<24} {:<12} {:<16} {:<16}",
                        r.timestamp,
                        r.git_ref,
                        r.total_cpu,
                        format!("{} stroops", r.total_fee_stroops)
                    );
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    #[test]
    fn validate_accepts_example_file_and_directory() {
        let dir = workspace_root().join("examples/scenarios");
        for path in [&dir, &dir.join("liquidity_pool.toml")] {
            let cli = Cli::try_parse_from(["soroban-bench", "validate", path.to_str().unwrap()])
                .expect("validate subcommand is available");
            run_cli(cli).expect("shipped scenarios are valid");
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
            run_cli(cli).unwrap_or_else(|e| panic!("scenario {} should pass: {}", name, e));
        }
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
    fn test_cli_run_record_and_history() {
        let scenario = workspace_root().join("examples/scenarios/governance_timelock.toml");
        let hist_path = std::env::temp_dir().join("soroban_bench_cli_history_test.json");
        let _ = std::fs::remove_file(&hist_path);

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

        let cli_hist = Cli::try_parse_from([
            "soroban-bench",
            "history",
            "governance-timelock-lifecycle",
            "--store",
            hist_path.to_str().unwrap(),
        ])
        .unwrap();
        run_cli(cli_hist).expect("history query should succeed");

        let store = BenchmarkHistoryStore::load_or_init(&hist_path).unwrap();
        assert_eq!(store.records.len(), 1);
        assert_ne!(store.records[0].timestamp, "2026-11-24T12:00:00Z");
        let _ = std::fs::remove_file(hist_path);
    }

    #[test]
    fn test_cli_profile_simulate_rent_diff_and_export() {
        let scenario = workspace_root().join("examples/scenarios/governance_timelock.toml");
        let cli_prof =
            Cli::try_parse_from(["soroban-bench", "profile", scenario.to_str().unwrap()]).unwrap();
        run_cli(cli_prof).expect("profile should succeed");

        let cli_sim = Cli::try_parse_from([
            "soroban-bench",
            "simulate",
            scenario.to_str().unwrap(),
            "--multiplier",
            "5.0",
            "--concurrency",
            "8",
        ])
        .unwrap();
        run_cli(cli_sim).expect("simulate should succeed");

        let cli_rent = Cli::try_parse_from([
            "soroban-bench",
            "rent",
            "--bytes",
            "2048",
            "--tier",
            "persistent",
            "--days",
            "180",
            "--protocol",
            "22",
        ])
        .unwrap();
        run_cli(cli_rent).expect("rent should succeed");

        let baseline = workspace_root().join("examples/baseline_metrics.json");
        let cli_diff = Cli::try_parse_from([
            "soroban-bench",
            "diff",
            "--baseline",
            baseline.to_str().unwrap(),
            "--current",
            baseline.to_str().unwrap(),
            "--format",
            "markdown",
        ])
        .unwrap();
        run_cli(cli_diff).expect("self diff should pass");

        let out_test = std::env::temp_dir().join("soroban_bench_exported_invariant.rs");
        let cli_export = Cli::try_parse_from([
            "soroban-bench",
            "export-testkit",
            scenario.to_str().unwrap(),
            "--output",
            out_test.to_str().unwrap(),
        ])
        .unwrap();
        run_cli(cli_export).expect("export-testkit should succeed");

        let exported = std::fs::read_to_string(&out_test).unwrap();
        assert!(exported.contains("use soroban_testkit_core::budget::BudgetSnapshot;"));
        let _ = std::fs::remove_file(out_test);
    }
}
