use soroban_bench_core::{
    build_synthetic_soroban_wasm, detect_git_ref, format_unix_utc, render_sparkline,
    stroops_to_xlm, BenchmarkHistoryStore, BenchmarkHtmlReporter, BenchmarkMetrics,
    BenchmarkScenario, ContractGasNode, FuzzDistribution, FuzzPercentiles, FuzzRunner,
    GenerativeInputStrategy, HotLoopDetector, IngestFormat, IngestedMetrics,
    NetworkCongestionProfile, PerStepDiffReport, ProtocolVersion, ScenarioStep, StepResult,
    StoragePortfolio, StorageRentCalculator, StorageTier, SubcallSpec, WasmAnalysisReport,
    WasmBudgetStatus, SOROBAN_MAINNET_WASM_LIMIT_BYTES,
};

#[test]
fn test_metrics_diff_calculation() {
    let baseline = BenchmarkMetrics {
        cpu_instructions: 1_000_000,
        memory_bytes: 50_000,
        ledger_read_entries: 5,
        ledger_write_entries: 2,
        ledger_read_bytes: 400,
        ledger_write_bytes: 200,
        estimated_fee_stroops: 15_000,
    };

    let current = BenchmarkMetrics {
        cpu_instructions: 1_050_000,
        memory_bytes: 55_000,
        ledger_read_entries: 5,
        ledger_write_entries: 2,
        ledger_read_bytes: 400,
        ledger_write_bytes: 200,
        estimated_fee_stroops: 16_000,
    };

    let diff = current.diff(&baseline);
    assert!((diff.cpu_instructions_pct - 5.0).abs() < 0.01);
    assert!((diff.memory_bytes_pct - 10.0).abs() < 0.01);
    assert!(diff.exceeds_threshold(4.0));
    assert!(!diff.exceeds_threshold(12.0));
}

#[test]
fn test_ingest_real_testkit_baseline_and_snapshot() {
    let baseline_json = r#"{
      "version": 1,
      "cases": {
        "deposit": { "cpu_insns": 369518, "mem_bytes": 66813 },
        "swap": { "cpu_insns": 256406, "mem_bytes": 47960 },
        "withdraw": { "cpu_insns": 359767, "mem_bytes": 66685 }
      }
    }"#;

    let ingested = IngestedMetrics::parse(baseline_json).expect("valid testkit baseline");
    assert_eq!(ingested.format, IngestFormat::TestkitBaseline);
    assert_eq!(ingested.named.len(), 3);
    assert_eq!(ingested.named["swap"].cpu_instructions, 256_406);
    assert_eq!(ingested.named["swap"].memory_bytes, 47_960);

    let agg = ingested.to_aggregate();
    assert_eq!(agg.cpu_instructions, 369_518 + 256_406 + 359_767);

    let snap_json = r#"{"cpu_insns": 32669, "mem_bytes": 5252}"#;
    let snap = IngestedMetrics::parse(snap_json).expect("valid testkit snapshot");
    assert_eq!(snap.format, IngestFormat::TestkitSnapshot);
    assert_eq!(snap.to_aggregate().cpu_instructions, 32_669);
}

#[test]
fn test_per_step_diff_catches_hidden_regression_inside_flat_total() {
    // Aggregate total stays identical (1_000_000), but `swap` regressed +25% while `deposit` improved -25%
    let base = IngestedMetrics::parse(
        r#"{"version":1,"cases":{"deposit":{"cpu_insns":500000,"mem_bytes":20000},"swap":{"cpu_insns":500000,"mem_bytes":20000}}}"#,
    )
    .unwrap();
    let curr = IngestedMetrics::parse(
        r#"{"version":1,"cases":{"deposit":{"cpu_insns":375000,"mem_bytes":20000},"swap":{"cpu_insns":625000,"mem_bytes":20000}}}"#,
    )
    .unwrap();

    let report = PerStepDiffReport::compare(&base, &curr, 5.0, None);
    assert_eq!(report.aggregate_diff.cpu_instructions_pct, 0.0);
    assert!(
        report.has_regressions,
        "Per-step diff must catch single-step regression hidden by flat aggregate"
    );
    let md = report.render_markdown();
    assert!(md.contains("`swap`"));
    assert!(md.contains("REGRESSION"));
}

#[test]
fn test_pure_rust_wasm_binary_inspection() {
    let bytes = build_synthetic_soroban_wasm(
        &["initialize", "deposit", "swap"],
        &[
            ("l", "get_contract_data"),
            ("l", "put_contract_data"),
            ("a", "require_auth"),
            ("d", "compute_hash_sha256"),
        ],
        // loop, call, i32.load, br_if
        &[0x03, 0x40, 0x10, 0x00, 0x28, 0x02, 0x00, 0x0d, 0x00, 0x0b],
        23,
    );

    let report = WasmAnalysisReport::inspect_bytes(
        &bytes,
        ProtocolVersion::Protocol23,
        SOROBAN_MAINNET_WASM_LIMIT_BYTES,
    )
    .expect("valid synthetic Soroban WASM");

    assert_eq!(report.status, WasmBudgetStatus::Pass);
    assert_eq!(
        report.exported_entrypoints,
        vec!["initialize", "deposit", "swap"]
    );
    assert_eq!(report.total_imports, 4);
    assert_eq!(report.host_imports_by_module["l (ledger/storage)"], 2);
    assert_eq!(report.host_imports_by_module["a (auth)"], 1);
    assert_eq!(report.host_imports_by_module["d (crypto)"], 1);
    assert_eq!(report.linear_memory_initial_pages, 16);
    assert_eq!(report.linear_memory_max_pages, Some(64));
    assert_eq!(report.bytecode.function_count, 3);
    assert!(report.bytecode.loop_ops >= 3);
    assert!(report.bytecode.call_ops >= 3);
    assert!(report.soroban_metadata.has_contract_spec);
    assert!(report.soroban_metadata.has_env_meta);
    assert_eq!(report.soroban_metadata.interface_protocol_version, Some(23));
    assert!(report.estimated_instantiate_cpu > 120_000);

    let md = report.render_markdown();
    assert!(md.contains("Soroban WASM Binary Analysis"));
    assert!(md.contains("initialize"));

    // Invalid binary should return Err
    assert!(WasmAnalysisReport::inspect_bytes(
        b"not-wasm",
        ProtocolVersion::Protocol23,
        SOROBAN_MAINNET_WASM_LIMIT_BYTES
    )
    .is_err());
}

#[test]
fn test_scenario_validation_detects_errors() {
    let invalid = BenchmarkScenario {
        name: "".to_string(),
        description: "".to_string(),
        steps: vec![
            ScenarioStep {
                name: "dup".to_string(),
                contract_method: "swap".to_string(),
                iterations: 0,
                expected_max_cpu: Some(0),
                expected_max_mem: None,
                contract_id: None,
                base_cpu_per_iter: None,
                base_mem_per_iter: None,
                subcalls: Vec::new(),
            },
            ScenarioStep {
                name: "dup".to_string(),
                contract_method: "".to_string(),
                iterations: 5,
                expected_max_cpu: None,
                expected_max_mem: None,
                contract_id: None,
                base_cpu_per_iter: None,
                base_mem_per_iter: None,
                subcalls: Vec::new(),
            },
        ],
    };

    let report = invalid.validate();
    assert!(!report.valid);
    assert!(report.error_count() >= 5);
}

#[test]
fn test_deterministic_fuzz_runner_reproducibility() {
    let scenario = BenchmarkScenario {
        name: "fuzz-test".to_string(),
        description: "Deterministic fuzzing test".to_string(),
        steps: vec![ScenarioStep {
            name: "swap".to_string(),
            contract_method: "swap".to_string(),
            iterations: 10,
            expected_max_cpu: Some(2_800_000),
            expected_max_mem: Some(150_000),
            contract_id: None,
            base_cpu_per_iter: Some(200_000),
            base_mem_per_iter: Some(10_000),
            subcalls: Vec::new(),
        }],
    };

    let r1 = FuzzRunner::run_scenario(&scenario, 200, 12345, FuzzDistribution::HeavyTail);
    let r2 = FuzzRunner::run_scenario(&scenario, 200, 12345, FuzzDistribution::HeavyTail);
    assert_eq!(r1[0].percentiles, r2[0].percentiles);
    assert_eq!(r1[0].min_cpu, r2[0].min_cpu);
    assert_eq!(r1[0].max_cpu, r2[0].max_cpu);
    assert!(r1[0].min_cpu <= r1[0].percentiles.p50_cpu);
    assert!(r1[0].percentiles.p50_cpu <= r1[0].percentiles.p95_cpu);
    assert!(r1[0].percentiles.p95_cpu <= r1[0].percentiles.p99_cpu);
    assert!(r1[0].percentiles.p99_cpu <= r1[0].max_cpu);
}

#[test]
fn test_storage_rent_protocol23_and_portfolio_forecast() {
    let calc = StorageRentCalculator::for_protocol(ProtocolVersion::Protocol23);
    let r20 = calc.project_restoration(2_048, ProtocolVersion::Protocol20);
    let r21 = calc.project_restoration(2_048, ProtocolVersion::Protocol21);
    let r22 = calc.project_restoration(2_048, ProtocolVersion::Protocol22);
    let r23 = calc.project_restoration(2_048, ProtocolVersion::Protocol23);
    assert!(r23.total_fee_stroops < r22.total_fee_stroops);
    assert!(r22.total_fee_stroops < r21.total_fee_stroops);
    assert!(r21.total_fee_stroops < r20.total_fee_stroops);
    assert!((stroops_to_xlm(10_000_000) - 1.0).abs() < f64::EPSILON);

    let p_rent = calc.project_rent_for_days(1_024, StorageTier::Persistent, 90);
    let t_rent = calc.project_rent_for_days(1_024, StorageTier::Temporary, 90);
    assert!(p_rent > t_rent);

    let portfolio_toml = r#"
        name = "amm-protocol-state"
        [[entries]]
        name = "pool-instance"
        bytes = 2048
        tier = "instance"
        count = 1
        ttl_ledgers = 518400

        [[entries]]
        name = "lp-balances"
        bytes = 256
        tier = "persistent"
        count = 500
        ttl_ledgers = 518400

        [[entries]]
        name = "price-cache"
        bytes = 128
        tier = "temporary"
        count = 20
        ttl_ledgers = 17280
    "#;
    let portfolio = StoragePortfolio::parse(portfolio_toml).expect("valid portfolio");
    let forecast = calc.forecast_portfolio(&portfolio, ProtocolVersion::Protocol23);
    assert_eq!(forecast.total_entries, 521);
    assert_eq!(forecast.entries[2].restoration_total_stroops, 0); // Temporary entries have 0 restoration
    assert!(forecast.total_rent_365_days_stroops > forecast.total_rent_90_days_stroops);
    let csv = forecast.render_csv();
    assert!(csv.contains("lp-balances,Persistent,500"));
    assert!(csv.contains("TOTAL,all,521"));
}

#[test]
fn test_profiler_folded_stacks_and_mermaid_export() {
    let mut root = ContractGasNode::new("PoolContract", "swap", 0, 100_000, 5_000);
    let mut child1 = ContractGasNode::new("VaultContract", "transfer", 1, 50_000, 2_000);
    let subchild = ContractGasNode::new("TokenLedger", "debit", 2, 25_000, 1_000);
    child1.add_child(subchild);
    let child2 = ContractGasNode::new("OracleContract", "get_price", 1, 25_000, 1_000);
    root.add_child(child1);
    root.add_child(child2);

    assert_eq!(root.total_cpu(), 200_000);
    assert_eq!(root.attribution_pct(200_000), 100.0);

    let folded = root.to_folded_stacks();
    assert!(folded.contains("PoolContract::swap 100000"));
    assert!(folded.contains("PoolContract::swap;VaultContract::transfer;TokenLedger::debit 25000"));
    assert!(folded.contains("PoolContract::swap;OracleContract::get_price 25000"));

    let mermaid = root.to_mermaid();
    assert!(mermaid.starts_with("flowchart TD\n"));
    assert!(mermaid.contains("N0 --> N1"));
    assert!(mermaid.contains("PoolContract::swap"));
}

#[test]
fn test_history_sparkline_deltas_and_pruning() {
    let spark = render_sparkline(&[100, 200, 300, 600, 400]);
    assert_eq!(spark.chars().count(), 5);
    assert_eq!(spark.chars().next(), Some('▁'));
    assert_eq!(spark.chars().nth(3), Some('█'));

    let tmp = std::env::temp_dir().join("bench_hist_trend_test.json");
    let _ = std::fs::remove_file(&tmp);
    let mut store = BenchmarkHistoryStore::default();

    for (idx, cpu) in [100_000u64, 102_000, 125_000].iter().enumerate() {
        let m = vec![BenchmarkMetrics {
            cpu_instructions: *cpu,
            memory_bytes: 20_000,
            ..Default::default()
        }];
        store
            .record_and_save(&tmp, "swap-scenario", &format!("c{idx}"), &m)
            .unwrap();
    }

    let trend = store.analyze_scenario("swap-scenario", None, 5.0);
    assert_eq!(trend.entries.len(), 3);
    assert_eq!(trend.regression_count, 1); // 102k -> 125k is +22.55%
    assert!(trend.entries[2].is_regression);
    assert!(trend.render_csv().contains("c2,125000"));

    let dropped = store.prune_and_save(&tmp, "swap-scenario", 2).unwrap();
    assert_eq!(dropped, 1);
    assert_eq!(store.query_scenario("swap-scenario").len(), 2);

    let _ = std::fs::remove_file(tmp);
}

#[test]
fn test_network_congestion_simulation() {
    let profile = NetworkCongestionProfile {
        fee_multiplier: 5.0,
        concurrency_level: 10,
        contention_probability: 0.1,
    };

    let metrics = BenchmarkMetrics {
        cpu_instructions: 500_000,
        memory_bytes: 20_000,
        ledger_read_entries: 2,
        ledger_write_entries: 1,
        ledger_read_bytes: 128,
        ledger_write_bytes: 64,
        estimated_fee_stroops: 10_000,
    };

    let outcome = profile.simulate(&metrics, 5);
    assert_eq!(outcome.total_transactions, 50);
    assert!(outcome.successful_transactions > 0);
    assert!(outcome.contested_transactions > 0);
    assert_eq!(outcome.average_fee_stroops, 50_000);
}

#[test]
fn test_html_reporter_output() {
    let scenario = BenchmarkScenario {
        name: "amm-benchmark".to_string(),
        description: "Automated Market Maker swap stress test".to_string(),
        steps: vec![ScenarioStep {
            name: "swap-exact-in".to_string(),
            contract_method: "swap".to_string(),
            iterations: 100,
            expected_max_cpu: Some(1_000_000),
            expected_max_mem: Some(50_000),
            contract_id: None,
            base_cpu_per_iter: None,
            base_mem_per_iter: None,
            subcalls: Vec::new(),
        }],
    };

    let metrics = vec![BenchmarkMetrics {
        cpu_instructions: 450_000,
        memory_bytes: 18_000,
        ledger_read_entries: 3,
        ledger_write_entries: 2,
        ledger_read_bytes: 200,
        ledger_write_bytes: 100,
        estimated_fee_stroops: 8_500,
    }];

    let html = BenchmarkHtmlReporter::render(&scenario, &metrics);
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("amm-benchmark"));
    assert!(html.contains("swap-exact-in"));
    assert!(html.contains("Chart"));
}

#[test]
fn test_fuzz_percentiles_and_hot_loop_detector() {
    let cpu_samples = vec![100, 200, 300, 400, 500, 600, 700, 800, 900, 1000];
    let mem_samples = vec![10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
    let p = FuzzPercentiles::calculate(cpu_samples, mem_samples);
    assert_eq!(p.p50_cpu, 600);
    assert_eq!(p.p95_cpu, 1000);
    assert_eq!(p.p99_cpu, 1000);

    let strat = GenerativeInputStrategy::IntegerRange { min: 1, max: 100 };
    assert!(matches!(
        strat,
        GenerativeInputStrategy::IntegerRange { min: 1, max: 100 }
    ));

    let mut root = ContractGasNode::new("PoolContract", "rebalance", 0, 600_000, 20_000);
    root.add_child(ContractGasNode::new(
        "OracleContract",
        "fetch_twap",
        1,
        400_000,
        10_000,
    ));
    let spots = HotLoopDetector::new(30.0).detect_hotspots(&root);
    assert_eq!(spots.len(), 2);
    assert!(spots[0].is_hot_loop);
    assert!(HotLoopDetector::render_heatmap_bar(60.0, 10).contains("60.0%"));
}

#[test]
fn test_step_result_budget_enforcement_and_utc_utils() {
    let step = ScenarioStep {
        name: "tight-budget".to_string(),
        contract_method: "execute".to_string(),
        iterations: 10,
        expected_max_cpu: Some(1_000_000),
        expected_max_mem: Some(50_000),
        contract_id: Some("GovernanceTimelock".to_string()),
        base_cpu_per_iter: Some(50_000),
        base_mem_per_iter: Some(2_000),
        subcalls: vec![SubcallSpec {
            contract_id: "VoteToken".to_string(),
            method: "get_votes".to_string(),
            cpu_per_iter: 20_000,
            mem_per_iter: 1_000,
            subcalls: Vec::new(),
        }],
    };

    assert!(StepResult::evaluate(&step, step.modeled_metrics()).passed);
    let fail = StepResult::evaluate(
        &step,
        BenchmarkMetrics {
            cpu_instructions: 2_500_000,
            memory_bytes: 80_000,
            ..Default::default()
        },
    );
    assert!(!fail.passed);
    assert_eq!(format_unix_utc(0), "1970-01-01T00:00:00Z");
    assert!(!detect_git_ref(env!("CARGO_MANIFEST_DIR")).is_empty());
}

#[test]
fn test_wasm_diff_detects_growth_and_export_changes() {
    let old_wasm = build_synthetic_soroban_wasm(
        &["initialize", "swap"],
        &[("l", "get_contract_data")],
        &[0x10, 0x00, 0x0b],
        22,
    );
    let new_wasm = build_synthetic_soroban_wasm(
        &["initialize", "swap", "flash_loan"],
        &[("l", "get_contract_data"), ("a", "require_auth")],
        &[0x03, 0x40, 0x10, 0x00, 0x28, 0x02, 0x00, 0x0b],
        23,
    );

    let base_rep = WasmAnalysisReport::inspect_bytes(
        &old_wasm,
        ProtocolVersion::Protocol23,
        SOROBAN_MAINNET_WASM_LIMIT_BYTES,
    )
    .unwrap();
    let curr_rep = WasmAnalysisReport::inspect_bytes(
        &new_wasm,
        ProtocolVersion::Protocol23,
        SOROBAN_MAINNET_WASM_LIMIT_BYTES,
    )
    .unwrap();

    let diff = soroban_bench_core::WasmDiffReport::compare(&base_rep, &curr_rep, Some(8));
    assert!(diff.size_delta_bytes > 0);
    assert!(diff.exceeds_growth_limit);
    assert_eq!(diff.added_exports, vec!["flash_loan"]);
    assert!(diff.removed_exports.is_empty());
    assert_eq!(diff.import_module_deltas.get("a (auth)"), Some(&1));

    let md = diff.render_markdown();
    assert!(md.contains("Soroban WASM Build Diff"));
    assert!(md.contains("flash_loan"));
}

#[test]
fn test_ttl_renewal_cadence_optimizer() {
    let calc = StorageRentCalculator::for_protocol(ProtocolVersion::Protocol23);
    let report = calc.optimize_renewal_cadence(
        2_048,
        StorageTier::Persistent,
        ProtocolVersion::Protocol23,
        365,
        10_000,
    );
    assert!(!report.options.is_empty());
    assert!(report.recommended_interval_days >= 90);
    assert!(report.savings_vs_frequent_pct > 0.0);
}

#[test]
fn test_bidirectional_testkit_budget_export_and_html_diff() {
    let sc = BenchmarkScenario {
        name: "roundtrip".to_string(),
        description: "Testkit roundtrip".to_string(),
        steps: vec![
            ScenarioStep {
                name: "deposit".to_string(),
                contract_method: "deposit".to_string(),
                iterations: 10,
                expected_max_cpu: Some(5_000_000),
                expected_max_mem: Some(200_000),
                contract_id: None,
                base_cpu_per_iter: Some(300_000),
                base_mem_per_iter: Some(10_000),
                subcalls: Vec::new(),
            },
            ScenarioStep {
                name: "swap".to_string(),
                contract_method: "swap".to_string(),
                iterations: 10,
                expected_max_cpu: Some(5_000_000),
                expected_max_mem: Some(200_000),
                contract_id: None,
                base_cpu_per_iter: Some(200_000),
                base_mem_per_iter: Some(8_000),
                subcalls: Vec::new(),
            },
        ],
    };

    let metrics: Vec<BenchmarkMetrics> = sc.steps.iter().map(|s| s.modeled_metrics()).collect();
    let exported = IngestedMetrics::from_scenario_run(&sc, &metrics);
    let json_str = exported.to_testkit_baseline_json();
    let reparsed = IngestedMetrics::parse(&json_str).expect("exported baseline must reparse");
    assert_eq!(reparsed.format, IngestFormat::TestkitBaseline);
    assert_eq!(reparsed.named["deposit"].cpu_instructions, 3_000_000);
    assert_eq!(reparsed.named["swap"].cpu_instructions, 2_000_000);

    let diff = PerStepDiffReport::compare(&reparsed, &reparsed, 5.0, None);
    let html = BenchmarkHtmlReporter::render_diff(&diff);
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("WITHIN BUDGET"));
    assert!(html.contains("deposit"));
}
