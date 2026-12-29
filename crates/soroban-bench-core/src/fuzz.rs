use crate::scenario::{BenchmarkScenario, ScenarioStep};
use serde::{Deserialize, Serialize};

/// Strategy for generating randomized input data for stress testing scenarios.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum GenerativeInputStrategy {
    /// Integer values within a range [min, max].
    IntegerRange { min: i128, max: i128 },
    /// Fixed-length pseudorandom byte buffers.
    RandomBytes { length: usize },
    /// Deterministic sequence of mock address strings.
    AddressSequence { prefix: String, count: u32 },
}

/// Workload distribution profile for generative benchmark fuzzing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FuzzDistribution {
    /// Uniform variance around baseline cost (0.75x .. 1.25x).
    Uniform,
    /// Realistic DeFi skewed tail (mostly moderate calls with rare expensive multi-hop bursts).
    HeavyTail,
    /// Alternating edge-case boundary bursts (tiny dust vs max payload spikes).
    BoundaryBurst,
}

/// Statistics calculated across parameterized fuzz iterations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FuzzPercentiles {
    pub p50_cpu: u64,
    pub p95_cpu: u64,
    pub p99_cpu: u64,
    pub p50_memory: u64,
    pub p95_memory: u64,
    pub p99_memory: u64,
}

impl FuzzPercentiles {
    /// Calculate 50th, 95th, and 99th percentiles from an execution sample list.
    pub fn calculate(mut cpu_samples: Vec<u64>, mut mem_samples: Vec<u64>) -> Self {
        if cpu_samples.is_empty() {
            return Self {
                p50_cpu: 0,
                p95_cpu: 0,
                p99_cpu: 0,
                p50_memory: 0,
                p95_memory: 0,
                p99_memory: 0,
            };
        }

        cpu_samples.sort_unstable();
        mem_samples.sort_unstable();

        let n = cpu_samples.len();
        let idx_50 = (n as f64 * 0.50).min((n - 1) as f64) as usize;
        let idx_95 = (n as f64 * 0.95).min((n - 1) as f64) as usize;
        let idx_99 = (n as f64 * 0.99).min((n - 1) as f64) as usize;

        Self {
            p50_cpu: cpu_samples[idx_50],
            p95_cpu: cpu_samples[idx_95],
            p99_cpu: cpu_samples[idx_99],
            p50_memory: mem_samples[idx_50],
            p95_memory: mem_samples[idx_95],
            p99_memory: mem_samples[idx_99],
        }
    }
}

/// Complete deterministic fuzzing distribution report for one scenario step.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FuzzRunReport {
    pub step_name: String,
    pub contract_method: String,
    pub samples: usize,
    pub seed: u64,
    pub distribution: FuzzDistribution,
    pub min_cpu: u64,
    pub max_cpu: u64,
    pub min_memory: u64,
    pub max_memory: u64,
    pub percentiles: FuzzPercentiles,
    pub budget_breaches: usize,
    pub breach_rate_pct: f64,
}

/// Deterministic, zero-dependency `xorshift64*` pseudo-random generator for reproducible fuzz runs.
#[derive(Debug, Clone)]
pub struct DeterministicRng {
    state: u64,
}

impl DeterministicRng {
    pub fn new(seed: u64) -> Self {
        let state = if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        };
        Self { state }
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Return a deterministic floating-point value in `[0.0, 1.0)`.
    pub fn next_unit_f64(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        (bits as f64) / ((1u64 << 53) as f64)
    }
}

/// Runner that executes deterministic generative workload fuzzing over [`BenchmarkScenario`] steps.
pub struct FuzzRunner;

impl FuzzRunner {
    /// Fuzz every step in `scenario` using `samples` deterministic workload draws seeded by `seed`.
    pub fn run_scenario(
        scenario: &BenchmarkScenario,
        samples: usize,
        seed: u64,
        distribution: FuzzDistribution,
    ) -> Vec<FuzzRunReport> {
        let mut rng = DeterministicRng::new(seed);
        scenario
            .steps
            .iter()
            .map(|step| Self::run_step(step, samples.max(1), seed, distribution, &mut rng))
            .collect()
    }

    fn run_step(
        step: &ScenarioStep,
        samples: usize,
        seed: u64,
        distribution: FuzzDistribution,
        rng: &mut DeterministicRng,
    ) -> FuzzRunReport {
        let base = step.modeled_metrics();
        let mut cpu_samples = Vec::with_capacity(samples);
        let mut mem_samples = Vec::with_capacity(samples);
        let mut breaches = 0usize;

        for idx in 0..samples {
            let u = rng.next_unit_f64();
            let u_mem = rng.next_unit_f64();

            let (cpu_factor, mem_factor) = match distribution {
                FuzzDistribution::Uniform => (0.75 + u * 0.50, 0.80 + u_mem * 0.40),
                FuzzDistribution::HeavyTail => {
                    // 88% typical calls (0.80x..1.15x), 10% busy calls (1.15x..1.45x),
                    // 2% extreme tail spikes (1.45x..1.90x)
                    let cpu_f = if u < 0.88 {
                        0.80 + (u / 0.88) * 0.35
                    } else if u < 0.98 {
                        1.15 + ((u - 0.88) / 0.10) * 0.30
                    } else {
                        1.45 + ((u - 0.98) / 0.02) * 0.45
                    };
                    let mem_f = 0.85 + u_mem * 0.35 + (cpu_f - 1.0).max(0.0) * 0.35;
                    (cpu_f, mem_f)
                }
                FuzzDistribution::BoundaryBurst => {
                    if idx % 10 == 0 {
                        (1.55 + u * 0.25, 1.30 + u_mem * 0.25)
                    } else if idx % 10 == 5 {
                        (0.45 + u * 0.15, 0.60 + u_mem * 0.15)
                    } else {
                        (0.90 + u * 0.20, 0.90 + u_mem * 0.20)
                    }
                }
            };

            let cpu = ((base.cpu_instructions as f64) * cpu_factor).round() as u64;
            let mem = ((base.memory_bytes as f64) * mem_factor).round() as u64;

            let cpu_exceeded = step.expected_max_cpu.is_some_and(|max| cpu > max);
            let mem_exceeded = step.expected_max_mem.is_some_and(|max| mem > max);
            if cpu_exceeded || mem_exceeded {
                breaches += 1;
            }

            cpu_samples.push(cpu);
            mem_samples.push(mem);
        }

        let min_cpu = *cpu_samples.iter().min().unwrap_or(&0);
        let max_cpu = *cpu_samples.iter().max().unwrap_or(&0);
        let min_memory = *mem_samples.iter().min().unwrap_or(&0);
        let max_memory = *mem_samples.iter().max().unwrap_or(&0);
        let percentiles = FuzzPercentiles::calculate(cpu_samples, mem_samples);
        let breach_rate_pct = (breaches as f64 / samples as f64) * 100.0;

        FuzzRunReport {
            step_name: step.name.clone(),
            contract_method: step.contract_method.clone(),
            samples,
            seed,
            distribution,
            min_cpu,
            max_cpu,
            min_memory,
            max_memory,
            percentiles,
            budget_breaches: breaches,
            breach_rate_pct,
        }
    }
}
