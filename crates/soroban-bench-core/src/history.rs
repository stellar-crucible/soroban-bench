use crate::metrics::BenchmarkMetrics;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Return the current system UTC time formatted as RFC 3339 (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn current_utc_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_unix_utc(secs)
}

/// Convert Unix epoch seconds into an ISO-8601 UTC string (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn format_unix_utc(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Render a Unicode block sparkline (`▁▂▃▄▅▆▇█`) representing a sequence of metric samples.
pub fn render_sparkline(values: &[u64]) -> String {
    const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    if values.is_empty() {
        return String::new();
    }
    let min = *values.iter().min().unwrap_or(&0);
    let max = *values.iter().max().unwrap_or(&0);
    if min == max {
        return std::iter::repeat_n(BLOCKS[3], values.len()).collect();
    }
    let span = (max - min) as f64;
    values
        .iter()
        .map(|&v| {
            let norm = (v - min) as f64 / span;
            let idx = ((norm * 7.0).round() as usize).min(7);
            BLOCKS[idx]
        })
        .collect()
}

/// Resolve the current Git short commit SHA by inspecting `.git/HEAD` without spawning subprocesses.
pub fn detect_git_ref<P: AsRef<Path>>(start_dir: P) -> String {
    let mut current = Some(start_dir.as_ref());
    while let Some(dir) = current {
        let git_dir = dir.join(".git");
        if git_dir.is_dir() {
            if let Ok(head_content) = std::fs::read_to_string(git_dir.join("HEAD")) {
                let head = head_content.trim();
                if let Some(ref_path) = head.strip_prefix("ref: ") {
                    if let Ok(sha) = std::fs::read_to_string(git_dir.join(ref_path.trim())) {
                        let sha = sha.trim();
                        if !sha.is_empty() {
                            return sha.chars().take(7).collect();
                        }
                    }
                    if let Ok(packed) = std::fs::read_to_string(git_dir.join("packed-refs")) {
                        for line in packed.lines() {
                            if line.starts_with('#') || line.starts_with('^') {
                                continue;
                            }
                            let mut parts = line.split_whitespace();
                            if let (Some(sha), Some(name)) = (parts.next(), parts.next()) {
                                if name == ref_path.trim() {
                                    return sha.chars().take(7).collect();
                                }
                            }
                        }
                    }
                    return ref_path.rsplit('/').next().unwrap_or("HEAD").to_string();
                } else if !head.is_empty() {
                    return head.chars().take(7).collect();
                }
            }
            break;
        }
        current = dir.parent();
    }
    "untracked".to_string()
}

/// An individual execution snapshot in the benchmark history.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoricalBenchmarkRecord {
    pub timestamp: String,
    pub scenario: String,
    pub git_ref: String,
    pub total_cpu: u64,
    pub total_memory: u64,
    pub total_fee_stroops: i64,
    pub step_metrics: Vec<BenchmarkMetrics>,
}

/// Commit-over-commit trend entry derived from a [`HistoricalBenchmarkRecord`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendEntry {
    pub timestamp: String,
    pub git_ref: String,
    pub total_cpu: u64,
    pub total_memory: u64,
    pub total_fee_stroops: i64,
    pub cpu_delta_pct: Option<f64>,
    pub mem_delta_pct: Option<f64>,
    pub is_regression: bool,
}

/// Trend report with sparklines and commit-over-commit regression alerts for a scenario.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioTrendReport {
    pub scenario: String,
    pub alert_threshold_pct: f64,
    pub cpu_sparkline: String,
    pub memory_sparkline: String,
    pub regression_count: usize,
    pub entries: Vec<TrendEntry>,
}

impl ScenarioTrendReport {
    /// Export the trend table as CSV.
    pub fn render_csv(&self) -> String {
        let mut out = String::from(
            "timestamp,git_ref,total_cpu,total_memory,total_fee_stroops,cpu_delta_pct,mem_delta_pct,is_regression\n",
        );
        for e in &self.entries {
            let cpu_d = e
                .cpu_delta_pct
                .map(|v| format!("{v:+.2}"))
                .unwrap_or_default();
            let mem_d = e
                .mem_delta_pct
                .map(|v| format!("{v:+.2}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "{},{},{},{},{},{},{},{}\n",
                e.timestamp,
                e.git_ref,
                e.total_cpu,
                e.total_memory,
                e.total_fee_stroops,
                cpu_d,
                mem_d,
                e.is_regression
            ));
        }
        out
    }
}

/// Registry of historical benchmark runs across commits, branches, and releases.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct BenchmarkHistoryStore {
    pub records: Vec<HistoricalBenchmarkRecord>,
}

impl BenchmarkHistoryStore {
    /// Load from a JSON file, or initialize an empty store if the file does not exist.
    pub fn load_or_init<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let p = path.as_ref();
        if p.exists() {
            let content = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
            let store: Self = serde_json::from_str(&content).map_err(|e| e.to_string())?;
            Ok(store)
        } else {
            Ok(Self::default())
        }
    }

    /// Record a scenario run and persist the updated history to disk using the current UTC timestamp.
    pub fn record_and_save<P: AsRef<Path>>(
        &mut self,
        path: P,
        scenario: &str,
        git_ref: &str,
        metrics: &[BenchmarkMetrics],
    ) -> Result<(), String> {
        let total_cpu: u64 = metrics.iter().map(|m| m.cpu_instructions).sum();
        let total_mem: u64 = metrics.iter().map(|m| m.memory_bytes).sum();
        let total_fee: i64 = metrics.iter().map(|m| m.estimated_fee_stroops).sum();

        let rec = HistoricalBenchmarkRecord {
            timestamp: current_utc_timestamp(),
            scenario: scenario.to_string(),
            git_ref: git_ref.to_string(),
            total_cpu,
            total_memory: total_mem,
            total_fee_stroops: total_fee,
            step_metrics: metrics.to_vec(),
        };

        self.records.push(rec);
        self.save(path)
    }

    /// Persist the current in-memory store to disk.
    pub fn save<P: AsRef<Path>>(&self, path: P) -> Result<(), String> {
        if let Some(parent) = path.as_ref().parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let serialized = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, serialized).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Retrieve all records for a specific scenario name.
    pub fn query_scenario(&self, scenario_name: &str) -> Vec<&HistoricalBenchmarkRecord> {
        self.records
            .iter()
            .filter(|r| r.scenario == scenario_name)
            .collect()
    }

    /// Analyze historical trend for `scenario_name`, computing sparklines, commit-over-commit
    /// percentage deltas, and spike alerts exceeding `alert_threshold_pct`.
    pub fn analyze_scenario(
        &self,
        scenario_name: &str,
        limit: Option<usize>,
        alert_threshold_pct: f64,
    ) -> ScenarioTrendReport {
        let all = self.query_scenario(scenario_name);
        let slice_start = match limit {
            Some(n) if n < all.len() => all.len() - n,
            _ => 0,
        };
        let window = &all[slice_start..];

        let mut entries = Vec::with_capacity(window.len());
        let mut prev_cpu: Option<u64> = None;
        let mut prev_mem: Option<u64> = None;
        let mut regression_count = 0usize;

        for rec in window {
            let cpu_delta_pct = prev_cpu.map(|p| pct_delta(rec.total_cpu, p));
            let mem_delta_pct = prev_mem.map(|p| pct_delta(rec.total_memory, p));
            let is_regression = cpu_delta_pct.is_some_and(|d| d > alert_threshold_pct)
                || mem_delta_pct.is_some_and(|d| d > alert_threshold_pct);
            if is_regression {
                regression_count += 1;
            }
            entries.push(TrendEntry {
                timestamp: rec.timestamp.clone(),
                git_ref: rec.git_ref.clone(),
                total_cpu: rec.total_cpu,
                total_memory: rec.total_memory,
                total_fee_stroops: rec.total_fee_stroops,
                cpu_delta_pct,
                mem_delta_pct,
                is_regression,
            });
            prev_cpu = Some(rec.total_cpu);
            prev_mem = Some(rec.total_memory);
        }

        let cpu_vals: Vec<u64> = entries.iter().map(|e| e.total_cpu).collect();
        let mem_vals: Vec<u64> = entries.iter().map(|e| e.total_memory).collect();

        ScenarioTrendReport {
            scenario: scenario_name.to_string(),
            alert_threshold_pct,
            cpu_sparkline: render_sparkline(&cpu_vals),
            memory_sparkline: render_sparkline(&mem_vals),
            regression_count,
            entries,
        }
    }

    /// Retain only the most recent `keep_last` runs for `scenario_name` (keeping all other
    /// scenarios intact) and save the store to disk. Returns the number of pruned records.
    pub fn prune_and_save<P: AsRef<Path>>(
        &mut self,
        path: P,
        scenario_name: &str,
        keep_last: usize,
    ) -> Result<usize, String> {
        let total_matching = self
            .records
            .iter()
            .filter(|r| r.scenario == scenario_name)
            .count();
        let to_drop = total_matching.saturating_sub(keep_last);
        if to_drop == 0 {
            return Ok(0);
        }

        let mut dropped = 0usize;
        self.records.retain(|r| {
            if r.scenario == scenario_name && dropped < to_drop {
                dropped += 1;
                false
            } else {
                true
            }
        });

        self.save(path)?;
        Ok(dropped)
    }
}

fn pct_delta(current: u64, previous: u64) -> f64 {
    if previous == 0 {
        return if current > 0 { 100.0 } else { 0.0 };
    }
    ((current as f64 - previous as f64) / previous as f64) * 100.0
}
