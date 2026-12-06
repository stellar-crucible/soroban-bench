use crate::metrics::BenchmarkMetrics;
use crate::profiler::ContractGasNode;
use serde::{Deserialize, Serialize};

/// High-level macro benchmark scenario configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchmarkScenario {
    pub name: String,
    pub description: String,
    pub steps: Vec<ScenarioStep>,
}

/// Optional nested cross-contract sub-invocation specification for gas call-tree profiling.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubcallSpec {
    pub contract_id: String,
    pub method: String,
    pub cpu_per_iter: u64,
    pub mem_per_iter: u64,
    #[serde(default)]
    pub subcalls: Vec<SubcallSpec>,
}

impl SubcallSpec {
    /// Materialize this specification into a hierarchical [`ContractGasNode`].
    pub fn to_gas_node(&self, depth: usize, iterations: u32) -> ContractGasNode {
        let mut node = ContractGasNode::new(
            &self.contract_id,
            &self.method,
            depth,
            self.cpu_per_iter * iterations as u64,
            self.mem_per_iter * iterations as u64,
        );
        for child in &self.subcalls {
            node.add_child(child.to_gas_node(depth + 1, iterations));
        }
        node
    }
}

/// An individual execution step in a benchmark scenario.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioStep {
    pub name: String,
    pub contract_method: String,
    pub iterations: u32,
    pub expected_max_cpu: Option<u64>,
    pub expected_max_mem: Option<u64>,
    /// Optional primary contract identifier for call-tree profiling.
    #[serde(default)]
    pub contract_id: Option<String>,
    /// Optional per-iteration modeled CPU cost (defaults to 250,000 when no measured file is supplied).
    #[serde(default)]
    pub base_cpu_per_iter: Option<u64>,
    /// Optional per-iteration modeled memory cost (defaults to 12,000 bytes).
    #[serde(default)]
    pub base_mem_per_iter: Option<u64>,
    /// Optional cross-contract sub-invocation hierarchy for profiling.
    #[serde(default)]
    pub subcalls: Vec<SubcallSpec>,
}

impl ScenarioStep {
    /// Compute modeled metrics when no external measured JSON snapshot is provided.
    pub fn modeled_metrics(&self) -> BenchmarkMetrics {
        let cpu_per_iter = self.base_cpu_per_iter.unwrap_or(250_000);
        let mem_per_iter = self.base_mem_per_iter.unwrap_or(12_000);
        BenchmarkMetrics {
            cpu_instructions: cpu_per_iter * self.iterations as u64,
            memory_bytes: mem_per_iter * self.iterations as u64,
            ledger_read_entries: self.iterations,
            ledger_write_entries: self.iterations / 2,
            ledger_read_bytes: self.iterations * 128,
            ledger_write_bytes: self.iterations * 64,
            estimated_fee_stroops: 5_000 * self.iterations as i64,
        }
    }

    /// Build a [`ContractGasNode`] call tree for this step from its scenario configuration.
    pub fn build_profile_tree(&self) -> ContractGasNode {
        let contract = self.contract_id.as_deref().unwrap_or("PrimaryContract");
        let own_cpu = self.base_cpu_per_iter.unwrap_or(150_000) * self.iterations as u64;
        let own_mem = self.base_mem_per_iter.unwrap_or(8_000) * self.iterations as u64;
        let mut root = ContractGasNode::new(contract, &self.contract_method, 0, own_cpu, own_mem);
        for sub in &self.subcalls {
            root.add_child(sub.to_gas_node(1, self.iterations));
        }
        root
    }
}

/// Outcome of running a single scenario step.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepResult {
    pub step_name: String,
    pub metrics: BenchmarkMetrics,
    pub passed: bool,
    pub notes: Option<String>,
}

impl StepResult {
    /// Evaluate a step's metrics against its configured `expected_max_cpu` and `expected_max_mem` bounds.
    pub fn evaluate(step: &ScenarioStep, metrics: BenchmarkMetrics) -> Self {
        let mut breaches = Vec::new();
        if let Some(max_cpu) = step.expected_max_cpu {
            if metrics.cpu_instructions > max_cpu {
                breaches.push(format!(
                    "CPU {} exceeded budget ceiling {}",
                    metrics.cpu_instructions, max_cpu
                ));
            }
        }
        if let Some(max_mem) = step.expected_max_mem {
            if metrics.memory_bytes > max_mem {
                breaches.push(format!(
                    "Memory {}B exceeded budget ceiling {}B",
                    metrics.memory_bytes, max_mem
                ));
            }
        }

        let passed = breaches.is_empty();
        let notes = if passed {
            None
        } else {
            Some(breaches.join("; "))
        };

        Self {
            step_name: step.name.clone(),
            metrics,
            passed,
            notes,
        }
    }
}

impl BenchmarkScenario {
    /// Load a benchmark scenario definition from a TOML string.
    pub fn from_toml(content: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(content)
    }

    /// Serialize a scenario to TOML format.
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }
}
