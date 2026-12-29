use crate::metrics::{BenchmarkMetrics, MetricDiff};
use crate::scenario::BenchmarkScenario;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Error returned when parsing external benchmark or `soroban-testkit` JSON artifacts.
#[derive(Debug, Error)]
pub enum IngestError {
    #[error("Unsupported or invalid metrics JSON: {0}")]
    Parse(String),
    #[error("Unsupported soroban-testkit baseline schema version {found} (supported: <= 1)")]
    UnsupportedBaselineVersion { found: u32 },
}

/// Detected source schema of an ingested metrics file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IngestFormat {
    /// `soroban-testkit` `BudgetBaseline` JSON (`{"version": 1, "cases": { ... }}`).
    TestkitBaseline,
    /// `soroban-testkit` single `BudgetSnapshot` JSON (`{"cpu_insns": ..., "mem_bytes": ...}`).
    TestkitSnapshot,
    /// `soroban-testkit` case-comparison JSON array (`[{"case": ..., "current": ...}]`).
    TestkitComparisonList,
    /// Native `soroban-bench` `BenchmarkMetrics` single object.
    BenchMetricsSingle,
    /// Native `soroban-bench` `Vec<BenchmarkMetrics>` per-step array.
    BenchMetricsList,
}

#[derive(Debug, Clone, Deserialize)]
struct RawTestkitSnapshot {
    cpu_insns: u64,
    mem_bytes: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct RawTestkitBaseline {
    version: u32,
    cases: BTreeMap<String, RawTestkitSnapshot>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawTestkitComparisonEntry {
    case: String,
    #[serde(alias = "head", alias = "after")]
    current: RawTestkitSnapshot,
}

fn snapshot_to_metrics(snap: &RawTestkitSnapshot) -> BenchmarkMetrics {
    // Estimate rough Soroban resource fee proportional to metered CPU and memory when
    // ledger footprint counters are not carried by a raw BudgetSnapshot.
    let estimated_fee_stroops =
        ((snap.cpu_insns / 10_000) + (snap.mem_bytes / 1_024)).max(100) as i64;
    BenchmarkMetrics {
        cpu_instructions: snap.cpu_insns,
        memory_bytes: snap.mem_bytes,
        ledger_read_entries: 0,
        ledger_write_entries: 0,
        ledger_read_bytes: 0,
        ledger_write_bytes: 0,
        estimated_fee_stroops,
    }
}

/// Normalized benchmark dataset parsed from `soroban-testkit` or `soroban-bench` JSON artifacts.
#[derive(Debug, Clone)]
pub struct IngestedMetrics {
    pub format: IngestFormat,
    /// Named cases (populated for `soroban-testkit` baselines and comparisons).
    pub named: BTreeMap<String, BenchmarkMetrics>,
    /// Ordered step metrics (populated for all formats).
    pub ordered: Vec<BenchmarkMetrics>,
}

impl IngestedMetrics {
    /// Auto-detect and parse any supported `soroban-testkit` or `soroban-bench` JSON report.
    pub fn parse(content: &str) -> Result<Self, IngestError> {
        let trimmed = content.trim();
        let value: serde_json::Value =
            serde_json::from_str(trimmed).map_err(|e| IngestError::Parse(e.to_string()))?;

        // 1. `soroban-testkit` BudgetBaseline: {"version": 1, "cases": { ... }}
        if value.is_object() && value.get("cases").is_some() && value.get("version").is_some() {
            let raw: RawTestkitBaseline =
                serde_json::from_value(value).map_err(|e| IngestError::Parse(e.to_string()))?;
            if raw.version > 1 {
                return Err(IngestError::UnsupportedBaselineVersion { found: raw.version });
            }
            let mut named = BTreeMap::new();
            let mut ordered = Vec::with_capacity(raw.cases.len());
            for (case_name, snap) in &raw.cases {
                let metrics = snapshot_to_metrics(snap);
                named.insert(case_name.clone(), metrics.clone());
                ordered.push(metrics);
            }
            return Ok(Self {
                format: IngestFormat::TestkitBaseline,
                named,
                ordered,
            });
        }

        // 2. `soroban-testkit` single BudgetSnapshot: {"cpu_insns": ..., "mem_bytes": ...}
        if value.is_object() && value.get("cpu_insns").is_some() && value.get("mem_bytes").is_some()
        {
            let raw: RawTestkitSnapshot =
                serde_json::from_value(value).map_err(|e| IngestError::Parse(e.to_string()))?;
            let metrics = snapshot_to_metrics(&raw);
            let mut named = BTreeMap::new();
            named.insert("snapshot".to_string(), metrics.clone());
            return Ok(Self {
                format: IngestFormat::TestkitSnapshot,
                named,
                ordered: vec![metrics],
            });
        }

        // 3. `soroban-testkit` comparison array: [{"case": ..., "current": {"cpu_insns": ...}}]
        if let Some(arr) = value.as_array() {
            if arr.first().is_some_and(|item| item.get("case").is_some()) {
                let entries: Vec<RawTestkitComparisonEntry> =
                    serde_json::from_value(value).map_err(|e| IngestError::Parse(e.to_string()))?;
                let mut named = BTreeMap::new();
                let mut ordered = Vec::with_capacity(entries.len());
                for entry in entries {
                    let metrics = snapshot_to_metrics(&entry.current);
                    named.insert(entry.case, metrics.clone());
                    ordered.push(metrics);
                }
                return Ok(Self {
                    format: IngestFormat::TestkitComparisonList,
                    named,
                    ordered,
                });
            }
        }

        // 4. Native `soroban-bench` Vec<BenchmarkMetrics>
        if value.is_array() {
            let list: Vec<BenchmarkMetrics> =
                serde_json::from_value(value).map_err(|e| IngestError::Parse(e.to_string()))?;
            let mut named = BTreeMap::new();
            for (idx, m) in list.iter().enumerate() {
                named.insert(format!("step-{}", idx + 1), m.clone());
            }
            return Ok(Self {
                format: IngestFormat::BenchMetricsList,
                named,
                ordered: list,
            });
        }

        // 5. Native `soroban-bench` single BenchmarkMetrics
        let single: BenchmarkMetrics =
            serde_json::from_value(value).map_err(|e| IngestError::Parse(e.to_string()))?;
        let mut named = BTreeMap::new();
        named.insert("total".to_string(), single.clone());
        Ok(Self {
            format: IngestFormat::BenchMetricsSingle,
            named,
            ordered: vec![single],
        })
    }

    /// Construct an [`IngestedMetrics`] dataset from a scenario run's per-step metrics so it
    /// can be exported directly to `soroban-testkit`'s `budget.json` schema.
    pub fn from_scenario_run(
        scenario: &BenchmarkScenario,
        step_metrics: &[BenchmarkMetrics],
    ) -> Self {
        let mut named = BTreeMap::new();
        let mut ordered = Vec::with_capacity(scenario.steps.len());
        for (idx, step) in scenario.steps.iter().enumerate() {
            let m = step_metrics.get(idx).cloned().unwrap_or_default();
            named.insert(step.name.clone(), m.clone());
            ordered.push(m);
        }
        Self {
            format: IngestFormat::TestkitBaseline,
            named,
            ordered,
        }
    }

    /// Serialize named metrics into canonical `soroban-testkit` `BudgetBaseline` JSON (`version: 1`)
    /// directly loadable by `soroban_testkit_core::budget::BudgetBaseline::load`.
    pub fn to_testkit_baseline_json(&self) -> String {
        let mut cases = BTreeMap::new();
        for (name, m) in &self.named {
            cases.insert(
                name.clone(),
                serde_json::json!({
                    "cpu_insns": m.cpu_instructions,
                    "mem_bytes": m.memory_bytes
                }),
            );
        }
        let payload = serde_json::json!({
            "version": 1,
            "cases": cases
        });
        serde_json::to_string_pretty(&payload).unwrap_or_default()
    }

    /// Aggregate all contained step/case metrics into one summary [`BenchmarkMetrics`].
    pub fn to_aggregate(&self) -> BenchmarkMetrics {
        let mut agg = BenchmarkMetrics::default();
        for m in &self.ordered {
            agg.cpu_instructions = agg.cpu_instructions.saturating_add(m.cpu_instructions);
            agg.memory_bytes = agg.memory_bytes.saturating_add(m.memory_bytes);
            agg.ledger_read_entries = agg
                .ledger_read_entries
                .saturating_add(m.ledger_read_entries);
            agg.ledger_write_entries = agg
                .ledger_write_entries
                .saturating_add(m.ledger_write_entries);
            agg.ledger_read_bytes = agg.ledger_read_bytes.saturating_add(m.ledger_read_bytes);
            agg.ledger_write_bytes = agg.ledger_write_bytes.saturating_add(m.ledger_write_bytes);
            agg.estimated_fee_stroops = agg
                .estimated_fee_stroops
                .saturating_add(m.estimated_fee_stroops);
        }
        agg
    }

    /// Match parsed metrics to each step of a [`BenchmarkScenario`].
    ///
    /// For named `soroban-testkit` baselines, matches by exact step name, exact contract method,
    /// or normalized kebab/snake case identifier, falling back to positional alignment only for
    /// unnamed `Vec<BenchmarkMetrics>` lists.
    pub fn match_scenario_steps(
        &self,
        scenario: &BenchmarkScenario,
    ) -> Vec<Option<BenchmarkMetrics>> {
        let is_named = matches!(
            self.format,
            IngestFormat::TestkitBaseline | IngestFormat::TestkitComparisonList
        );

        scenario
            .steps
            .iter()
            .enumerate()
            .map(|(idx, step)| {
                if is_named {
                    if let Some(m) = self.named.get(&step.name) {
                        return Some(m.clone());
                    }
                    if let Some(m) = self.named.get(&step.contract_method) {
                        return Some(m.clone());
                    }
                    let norm_name = normalize_case_key(&step.name);
                    let norm_method = normalize_case_key(&step.contract_method);
                    for (k, v) in &self.named {
                        let norm_k = normalize_case_key(k);
                        if norm_k == norm_name || norm_k == norm_method {
                            return Some(v.clone());
                        }
                    }
                    None
                } else {
                    self.ordered.get(idx).cloned()
                }
            })
            .collect()
    }
}

fn normalize_case_key(input: &str) -> String {
    input
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Regression comparison row for an individual scenario step or `soroban-testkit` case.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerStepDiffRow {
    pub name: String,
    pub baseline: Option<BenchmarkMetrics>,
    pub current: Option<BenchmarkMetrics>,
    pub diff: Option<MetricDiff>,
    pub regressed: bool,
}

/// Complete per-step/per-case regression diff report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerStepDiffReport {
    pub threshold_pct: f64,
    pub rows: Vec<PerStepDiffRow>,
    pub aggregate_baseline: BenchmarkMetrics,
    pub aggregate_current: BenchmarkMetrics,
    pub aggregate_diff: MetricDiff,
    pub has_regressions: bool,
}

impl PerStepDiffReport {
    /// Compare two [`IngestedMetrics`] datasets case-by-case or step-by-step.
    pub fn compare(
        baseline: &IngestedMetrics,
        current: &IngestedMetrics,
        threshold_pct: f64,
        scenario: Option<&BenchmarkScenario>,
    ) -> Self {
        let mut rows = Vec::new();

        let use_named_cases = matches!(
            baseline.format,
            IngestFormat::TestkitBaseline | IngestFormat::TestkitComparisonList
        ) || matches!(
            current.format,
            IngestFormat::TestkitBaseline | IngestFormat::TestkitComparisonList
        );

        if use_named_cases {
            let mut all_keys: Vec<String> = baseline.named.keys().cloned().collect();
            for k in current.named.keys() {
                if !all_keys.contains(k) {
                    all_keys.push(k.clone());
                }
            }
            all_keys.sort();

            for key in all_keys {
                let b = baseline.named.get(&key).cloned();
                let c = current.named.get(&key).cloned();
                let diff = match (&b, &c) {
                    (Some(bm), Some(cm)) => Some(cm.diff(bm)),
                    _ => None,
                };
                let regressed = diff
                    .as_ref()
                    .is_some_and(|d| d.exceeds_threshold(threshold_pct));
                rows.push(PerStepDiffRow {
                    name: key,
                    baseline: b,
                    current: c,
                    diff,
                    regressed,
                });
            }
        } else {
            let max_len = baseline.ordered.len().max(current.ordered.len());
            for idx in 0..max_len {
                let label = scenario
                    .and_then(|sc| sc.steps.get(idx))
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| format!("step-{}", idx + 1));
                let b = baseline.ordered.get(idx).cloned();
                let c = current.ordered.get(idx).cloned();
                let diff = match (&b, &c) {
                    (Some(bm), Some(cm)) => Some(cm.diff(bm)),
                    _ => None,
                };
                let regressed = diff
                    .as_ref()
                    .is_some_and(|d| d.exceeds_threshold(threshold_pct));
                rows.push(PerStepDiffRow {
                    name: label,
                    baseline: b,
                    current: c,
                    diff,
                    regressed,
                });
            }
        }

        let aggregate_baseline = baseline.to_aggregate();
        let aggregate_current = current.to_aggregate();
        let aggregate_diff = aggregate_current.diff(&aggregate_baseline);
        let has_regressions =
            rows.iter().any(|r| r.regressed) || aggregate_diff.exceeds_threshold(threshold_pct);

        Self {
            threshold_pct,
            rows,
            aggregate_baseline,
            aggregate_current,
            aggregate_diff,
            has_regressions,
        }
    }

    /// Render the per-step comparison table as GitHub-flavored Markdown.
    pub fn render_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str("## 📊 Soroban Per-Step Gas Regression Report\n\n");
        out.push_str("| Step / Case | Base CPU | Current CPU | CPU Δ% | Base Mem | Current Mem | Mem Δ% | Status |\n");
        out.push_str("|---|---|---|---|---|---|---|---|\n");

        for row in &self.rows {
            let b_cpu = row
                .baseline
                .as_ref()
                .map(|m| m.cpu_instructions.to_string())
                .unwrap_or_else(|| "—".to_string());
            let c_cpu = row
                .current
                .as_ref()
                .map(|m| m.cpu_instructions.to_string())
                .unwrap_or_else(|| "—".to_string());
            let b_mem = row
                .baseline
                .as_ref()
                .map(|m| format!("{} B", m.memory_bytes))
                .unwrap_or_else(|| "—".to_string());
            let c_mem = row
                .current
                .as_ref()
                .map(|m| format!("{} B", m.memory_bytes))
                .unwrap_or_else(|| "—".to_string());
            let (cpu_pct, mem_pct, status) = match &row.diff {
                Some(d) => (
                    format!("{:+.2}%", d.cpu_instructions_pct),
                    format!("{:+.2}%", d.memory_bytes_pct),
                    if row.regressed {
                        "❌ REGRESSION"
                    } else {
                        "✅ PASS"
                    },
                ),
                None if row.baseline.is_none() => {
                    ("new".to_string(), "new".to_string(), "🆕 ADDED")
                }
                None => ("removed".to_string(), "removed".to_string(), "➖ REMOVED"),
            };

            out.push_str(&format!(
                "| `{}` | {} | {} | {} | {} | {} | {} | {} |\n",
                row.name, b_cpu, c_cpu, cpu_pct, b_mem, c_mem, mem_pct, status
            ));
        }

        out.push_str(&format!(
            "| **TOTAL** | **{}** | **{}** | **{:+.2}%** | **{} B** | **{} B** | **{:+.2}%** | **{}** |\n",
            self.aggregate_baseline.cpu_instructions,
            self.aggregate_current.cpu_instructions,
            self.aggregate_diff.cpu_instructions_pct,
            self.aggregate_baseline.memory_bytes,
            self.aggregate_current.memory_bytes,
            self.aggregate_diff.memory_bytes_pct,
            if self.has_regressions {
                "❌ REGRESSION"
            } else {
                "✅ PASS"
            }
        ));

        out
    }
}
