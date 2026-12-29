use crate::metrics::BenchmarkMetrics;
use crate::profiler::ContractGasNode;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// High-level macro benchmark scenario configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchmarkScenario {
    pub name: String,
    pub description: String,
    pub steps: Vec<ScenarioStep>,
}

/// Severity of a scenario validation issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValidationSeverity {
    Error,
    Warning,
}

/// Single schema or semantic validation finding for a benchmark scenario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationIssue {
    pub step: Option<String>,
    pub field: String,
    pub severity: ValidationSeverity,
    pub message: String,
}

/// Aggregated validation outcome for a [`BenchmarkScenario`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationReport {
    pub scenario_name: String,
    pub step_count: usize,
    pub valid: bool,
    pub issues: Vec<ValidationIssue>,
}

impl ValidationReport {
    pub fn error_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Error)
            .count()
    }

    pub fn warning_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Warning)
            .count()
    }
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

    fn validate_recursive(&self, step_name: &str, issues: &mut Vec<ValidationIssue>) {
        if self.contract_id.trim().is_empty() {
            issues.push(ValidationIssue {
                step: Some(step_name.to_string()),
                field: "subcalls.contract_id".to_string(),
                severity: ValidationSeverity::Error,
                message: "subcall `contract_id` must not be empty".to_string(),
            });
        }
        if self.method.trim().is_empty() {
            issues.push(ValidationIssue {
                step: Some(step_name.to_string()),
                field: "subcalls.method".to_string(),
                severity: ValidationSeverity::Error,
                message: "subcall `method` must not be empty".to_string(),
            });
        }
        if self.cpu_per_iter == 0 {
            issues.push(ValidationIssue {
                step: Some(step_name.to_string()),
                field: "subcalls.cpu_per_iter".to_string(),
                severity: ValidationSeverity::Warning,
                message: format!(
                    "subcall `{}::{}` declares 0 CPU instructions per iteration",
                    self.contract_id, self.method
                ),
            });
        }
        for child in &self.subcalls {
            child.validate_recursive(step_name, issues);
        }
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

    /// Validate scenario syntax, step uniqueness, iteration counts, budget ceilings, and subcalls.
    pub fn validate(&self) -> ValidationReport {
        let mut issues = Vec::new();

        if self.name.trim().is_empty() {
            issues.push(ValidationIssue {
                step: None,
                field: "name".to_string(),
                severity: ValidationSeverity::Error,
                message: "scenario `name` must not be empty".to_string(),
            });
        }
        if self.description.trim().is_empty() {
            issues.push(ValidationIssue {
                step: None,
                field: "description".to_string(),
                severity: ValidationSeverity::Warning,
                message: "scenario `description` is empty".to_string(),
            });
        }
        if self.steps.is_empty() {
            issues.push(ValidationIssue {
                step: None,
                field: "steps".to_string(),
                severity: ValidationSeverity::Error,
                message: "scenario must contain at least one `[[steps]]` entry".to_string(),
            });
        }

        let mut seen_names = HashSet::new();
        for (idx, step) in self.steps.iter().enumerate() {
            let step_label = if step.name.trim().is_empty() {
                format!("steps[{idx}]")
            } else {
                step.name.clone()
            };

            if step.name.trim().is_empty() {
                issues.push(ValidationIssue {
                    step: Some(step_label.clone()),
                    field: "name".to_string(),
                    severity: ValidationSeverity::Error,
                    message: "step `name` must not be empty".to_string(),
                });
            } else if !seen_names.insert(step.name.clone()) {
                issues.push(ValidationIssue {
                    step: Some(step_label.clone()),
                    field: "name".to_string(),
                    severity: ValidationSeverity::Error,
                    message: format!("duplicate step name `{}`", step.name),
                });
            }

            if step.contract_method.trim().is_empty() {
                issues.push(ValidationIssue {
                    step: Some(step_label.clone()),
                    field: "contract_method".to_string(),
                    severity: ValidationSeverity::Error,
                    message: "step `contract_method` must not be empty".to_string(),
                });
            }

            if step.iterations == 0 {
                issues.push(ValidationIssue {
                    step: Some(step_label.clone()),
                    field: "iterations".to_string(),
                    severity: ValidationSeverity::Error,
                    message: "step `iterations` must be greater than 0".to_string(),
                });
            }

            if let Some(0) = step.expected_max_cpu {
                issues.push(ValidationIssue {
                    step: Some(step_label.clone()),
                    field: "expected_max_cpu".to_string(),
                    severity: ValidationSeverity::Error,
                    message: "`expected_max_cpu` must be positive when specified".to_string(),
                });
            }
            if let Some(0) = step.expected_max_mem {
                issues.push(ValidationIssue {
                    step: Some(step_label.clone()),
                    field: "expected_max_mem".to_string(),
                    severity: ValidationSeverity::Error,
                    message: "`expected_max_mem` must be positive when specified".to_string(),
                });
            }

            if step.iterations > 0 {
                let eval = StepResult::evaluate(step, step.modeled_metrics());
                if !eval.passed {
                    if let Some(note) = eval.notes {
                        issues.push(ValidationIssue {
                            step: Some(step_label.clone()),
                            field: "expected_max_cpu/mem".to_string(),
                            severity: ValidationSeverity::Warning,
                            message: format!(
                                "modeled baseline already exceeds declared ceiling ({note})"
                            ),
                        });
                    }
                }
            }

            for sub in &step.subcalls {
                sub.validate_recursive(&step_label, &mut issues);
            }
        }

        let valid = !issues
            .iter()
            .any(|i| i.severity == ValidationSeverity::Error);

        ValidationReport {
            scenario_name: self.name.clone(),
            step_count: self.steps.len(),
            valid,
            issues,
        }
    }
}
