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
}
