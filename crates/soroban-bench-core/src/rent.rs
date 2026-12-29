use serde::{Deserialize, Serialize};

/// Number of stroops per 1 XLM (`10^7`).
pub const STROOPS_PER_XLM: f64 = 10_000_000.0;

/// Convert stroops into XLM for human-readable budget reports.
pub fn stroops_to_xlm(stroops: i64) -> f64 {
    stroops as f64 / STROOPS_PER_XLM
}

/// Storage tier under Stellar Soroban state archival.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StorageTier {
    Instance,
    Persistent,
    Temporary,
}

/// Stellar Protocol version configuration for rent and state archival calculations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProtocolVersion {
    Protocol20,
    Protocol21,
    Protocol22,
    /// Protocol 23 (CAP-0062 / CAP-0066 Soroban live state archival and reduced restoration overhead).
    Protocol23,
}

/// Ledger rent calculation result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RentCalculation {
    /// Number of bytes stored in the ledger entry.
    pub entry_bytes: usize,
    /// Storage classification tier.
    pub tier: StorageTier,
    /// Minimum ledger sequence retention target.
    pub target_ttl_ledgers: u32,
    /// Approximate rent fee in stroops for 30 days (~518,400 ledgers).
    pub rent_30_days_stroops: i64,
    /// Approximate rent fee in stroops for 90 days.
    pub rent_90_days_stroops: i64,
    /// Approximate rent fee in stroops for 365 days.
    pub rent_365_days_stroops: i64,
}

/// Estimated cost to restore an archived storage entry back to active state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestorationEstimate {
    pub protocol: ProtocolVersion,
    pub entry_bytes: usize,
    /// Base restoration flat fee in stroops.
    pub base_restore_fee_stroops: i64,
    /// Byte-dependent restoration fee in stroops.
    pub byte_fee_stroops: i64,
    /// Total restoration fee in stroops.
    pub total_fee_stroops: i64,
}

/// A single entry group within a multi-entry contract storage portfolio.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioEntry {
    pub name: String,
    pub bytes: usize,
    pub tier: StorageTier,
    #[serde(default = "default_entry_count")]
    pub count: usize,
    #[serde(default = "default_ttl_ledgers")]
    pub ttl_ledgers: u32,
}

fn default_entry_count() -> usize {
    1
}

fn default_ttl_ledgers() -> u32 {
    518_400
}

/// Multi-entry contract storage portfolio specification (loadable from TOML or JSON).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoragePortfolio {
    pub name: String,
    pub entries: Vec<PortfolioEntry>,
}

impl StoragePortfolio {
    /// Parse a portfolio from JSON or TOML automatically.
    pub fn parse(content: &str) -> Result<Self, String> {
        if content.trim_start().starts_with('{') {
            serde_json::from_str(content).map_err(|e| format!("invalid JSON portfolio: {e}"))
        } else {
            toml::from_str(content).map_err(|e| format!("invalid TOML portfolio: {e}"))
        }
    }
}

/// Cost breakdown for one entry group in a [`PortfolioForecast`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioEntryForecast {
    pub name: String,
    pub tier: StorageTier,
    pub count: usize,
    pub bytes_per_entry: usize,
    pub total_bytes: usize,
    pub rent_30_days_stroops: i64,
    pub rent_90_days_stroops: i64,
    pub rent_365_days_stroops: i64,
    pub restoration_total_stroops: i64,
}

/// Aggregated multi-entry protocol storage budget forecast.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioForecast {
    pub portfolio_name: String,
    pub protocol: ProtocolVersion,
    pub total_entries: usize,
    pub total_bytes: usize,
    pub entries: Vec<PortfolioEntryForecast>,
    pub total_rent_30_days_stroops: i64,
    pub total_rent_90_days_stroops: i64,
    pub total_rent_365_days_stroops: i64,
    pub total_restoration_stroops: i64,
}

impl PortfolioForecast {
    /// Render the portfolio cost table as CSV.
    pub fn render_csv(&self) -> String {
        let mut out = String::from(
            "name,tier,count,bytes_per_entry,total_bytes,rent_30d_stroops,rent_90d_stroops,rent_365d_stroops,restoration_stroops\n",
        );
        for e in &self.entries {
            out.push_str(&format!(
                "{},{:?},{},{},{},{},{},{},{}\n",
                e.name,
                e.tier,
                e.count,
                e.bytes_per_entry,
                e.total_bytes,
                e.rent_30_days_stroops,
                e.rent_90_days_stroops,
                e.rent_365_days_stroops,
                e.restoration_total_stroops
            ));
        }
        out.push_str(&format!(
            "TOTAL,all,{},-,{},{},{},{},{}\n",
            self.total_entries,
            self.total_bytes,
            self.total_rent_30_days_stroops,
            self.total_rent_90_days_stroops,
            self.total_rent_365_days_stroops,
            self.total_restoration_stroops
        ));
        out
    }
}

/// Single renewal interval candidate evaluated by [`StorageRentCalculator::optimize_renewal_cadence`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CadenceOption {
    pub interval_days: u32,
    pub renewals_per_horizon: u32,
    pub rent_stroops: i64,
    pub tx_fees_stroops: i64,
    pub total_cost_stroops: i64,
}

/// Optimal TTL renewal strategy recommendation over a planning horizon.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CadenceOptimizationReport {
    pub entry_bytes: usize,
    pub tier: StorageTier,
    pub protocol: ProtocolVersion,
    pub horizon_days: u32,
    pub tx_base_fee_stroops: i64,
    pub recommended_interval_days: u32,
    pub recommended_total_stroops: i64,
    pub savings_vs_frequent_pct: f64,
    pub options: Vec<CadenceOption>,
}

/// Utility for calculating Soroban state archiving and TTL extension rent fees.
pub struct StorageRentCalculator {
    /// Fee per byte per ledger (in fractions of stroop, typically parameterized by protocol constants).
    fee_per_byte_per_ledger: f64,
}

impl Default for StorageRentCalculator {
    fn default() -> Self {
        Self {
            fee_per_byte_per_ledger: 0.0001,
        }
    }
}

impl StorageRentCalculator {
    pub fn new(fee_per_byte_per_ledger: f64) -> Self {
        Self {
            fee_per_byte_per_ledger,
        }
    }

    /// Return a calculator calibrated to the fee-per-byte-per-ledger rate of a Stellar protocol.
    pub fn for_protocol(protocol: ProtocolVersion) -> Self {
        let rate = match protocol {
            ProtocolVersion::Protocol20 => 0.00012,
            ProtocolVersion::Protocol21 => 0.00010,
            ProtocolVersion::Protocol22 => 0.00009,
            ProtocolVersion::Protocol23 => 0.00008,
        };
        Self::new(rate)
    }

    /// Calculate rent projection for a ledger entry.
    pub fn project_rent(
        &self,
        entry_bytes: usize,
        tier: StorageTier,
        target_ttl_ledgers: u32,
    ) -> RentCalculation {
        let ledgers_per_day = 17_280.0;
        let ledgers_30d = 30.0 * ledgers_per_day;
        let ledgers_90d = 90.0 * ledgers_per_day;
        let ledgers_365d = 365.0 * ledgers_per_day;

        let multiplier = match tier {
            StorageTier::Temporary => 0.5,
            StorageTier::Instance => 1.0,
            StorageTier::Persistent => 1.0,
        };

        let rent_30 = (entry_bytes as f64 * ledgers_30d * self.fee_per_byte_per_ledger * multiplier)
            .ceil() as i64;
        let rent_90 = (entry_bytes as f64 * ledgers_90d * self.fee_per_byte_per_ledger * multiplier)
            .ceil() as i64;
        let rent_365 =
            (entry_bytes as f64 * ledgers_365d * self.fee_per_byte_per_ledger * multiplier).ceil()
                as i64;

        RentCalculation {
            entry_bytes,
            tier,
            target_ttl_ledgers,
            rent_30_days_stroops: rent_30,
            rent_90_days_stroops: rent_90,
            rent_365_days_stroops: rent_365,
        }
    }

    /// Calculate rent projection for an arbitrary number of days.
    pub fn project_rent_for_days(&self, entry_bytes: usize, tier: StorageTier, days: u32) -> i64 {
        let ledgers_per_day = 17_280.0;
        let ledgers = days as f64 * ledgers_per_day;
        let multiplier = match tier {
            StorageTier::Temporary => 0.5,
            StorageTier::Instance => 1.0,
            StorageTier::Persistent => 1.0,
        };
        (entry_bytes as f64 * ledgers * self.fee_per_byte_per_ledger * multiplier).ceil() as i64
    }

    /// Calculate restoration fee projection for restoring archived state back into active ledger.
    pub fn project_restoration(
        &self,
        entry_bytes: usize,
        protocol: ProtocolVersion,
    ) -> RestorationEstimate {
        let (base_fee, per_byte_multiplier) = match protocol {
            ProtocolVersion::Protocol20 => (10_000, 2.0),
            ProtocolVersion::Protocol21 => (8_000, 1.8),
            ProtocolVersion::Protocol22 => (6_500, 1.5),
            ProtocolVersion::Protocol23 => (5_000, 1.25),
        };

        let byte_fee = (entry_bytes as f64 * per_byte_multiplier).ceil() as i64;
        let total = base_fee + byte_fee;

        RestorationEstimate {
            protocol,
            entry_bytes,
            base_restore_fee_stroops: base_fee,
            byte_fee_stroops: byte_fee,
            total_fee_stroops: total,
        }
    }

    /// Forecast aggregate rent and worst-case archival restoration costs for a multi-entry portfolio.
    pub fn forecast_portfolio(
        &self,
        portfolio: &StoragePortfolio,
        protocol: ProtocolVersion,
    ) -> PortfolioForecast {
        let mut entry_forecasts = Vec::with_capacity(portfolio.entries.len());
        let mut total_entries = 0usize;
        let mut total_bytes = 0usize;
        let mut total_30 = 0i64;
        let mut total_90 = 0i64;
        let mut total_365 = 0i64;
        let mut total_restore = 0i64;

        for entry in &portfolio.entries {
            let count = entry.count.max(1);
            let single_rent = self.project_rent(entry.bytes, entry.tier, entry.ttl_ledgers);
            let single_restore = if entry.tier == StorageTier::Temporary {
                // Temporary entries are purged on expiry and cannot be restored.
                0
            } else {
                self.project_restoration(entry.bytes, protocol)
                    .total_fee_stroops
            };

            let r30 = single_rent
                .rent_30_days_stroops
                .saturating_mul(count as i64);
            let r90 = single_rent
                .rent_90_days_stroops
                .saturating_mul(count as i64);
            let r365 = single_rent
                .rent_365_days_stroops
                .saturating_mul(count as i64);
            let rest = single_restore.saturating_mul(count as i64);
            let group_bytes = entry.bytes.saturating_mul(count);

            total_entries += count;
            total_bytes += group_bytes;
            total_30 += r30;
            total_90 += r90;
            total_365 += r365;
            total_restore += rest;

            entry_forecasts.push(PortfolioEntryForecast {
                name: entry.name.clone(),
                tier: entry.tier,
                count,
                bytes_per_entry: entry.bytes,
                total_bytes: group_bytes,
                rent_30_days_stroops: r30,
                rent_90_days_stroops: r90,
                rent_365_days_stroops: r365,
                restoration_total_stroops: rest,
            });
        }

        PortfolioForecast {
            portfolio_name: portfolio.name.clone(),
            protocol,
            total_entries,
            total_bytes,
            entries: entry_forecasts,
            total_rent_30_days_stroops: total_30,
            total_rent_90_days_stroops: total_90,
            total_rent_365_days_stroops: total_365,
            total_restoration_stroops: total_restore,
        }
    }

    /// Compare TTL renewal cadences (7d, 14d, 30d, 60d, 90d, 180d, 365d) over `horizon_days`,
    /// balancing rent accrual, extension transaction fees, and protocol write-overhead multipliers
    /// to recommend the lowest total ownership cost strategy.
    pub fn optimize_renewal_cadence(
        &self,
        entry_bytes: usize,
        tier: StorageTier,
        protocol: ProtocolVersion,
        horizon_days: u32,
        tx_base_fee_stroops: i64,
    ) -> CadenceOptimizationReport {
        let horizon = horizon_days.max(1);
        // Temporary storage max practical TTL window is shorter than persistent (~30-60d typical).
        let candidates: &[u32] = match tier {
            StorageTier::Temporary => &[7, 14, 30, 60],
            StorageTier::Instance | StorageTier::Persistent => &[7, 14, 30, 60, 90, 180, 365],
        };

        let mut options = Vec::new();
        for &interval in candidates {
            let eff_interval = interval.min(horizon);
            if options
                .iter()
                .any(|o: &CadenceOption| o.interval_days == eff_interval)
            {
                continue;
            }
            let renewals = horizon.div_ceil(eff_interval);
            let covered_days = renewals.saturating_mul(eff_interval);
            // Rent covers the exact horizon + small overshoot when horizon isn't an exact multiple.
            let rent_stroops = self.project_rent_for_days(entry_bytes, tier, covered_days);
            // Each `extend_ttl` invocation incurs base inclusion + footprint write fee overhead.
            let per_tx_fee = tx_base_fee_stroops.max(100) + (entry_bytes as i64 / 4).max(50);
            let tx_fees_stroops = per_tx_fee.saturating_mul(renewals as i64);
            let total_cost_stroops = rent_stroops.saturating_add(tx_fees_stroops);

            options.push(CadenceOption {
                interval_days: eff_interval,
                renewals_per_horizon: renewals,
                rent_stroops,
                tx_fees_stroops,
                total_cost_stroops,
            });
        }

        let best = options
            .iter()
            .min_by_key(|o| o.total_cost_stroops)
            .cloned()
            .unwrap_or(CadenceOption {
                interval_days: horizon,
                renewals_per_horizon: 1,
                rent_stroops: self.project_rent_for_days(entry_bytes, tier, horizon),
                tx_fees_stroops: tx_base_fee_stroops,
                total_cost_stroops: self.project_rent_for_days(entry_bytes, tier, horizon)
                    + tx_base_fee_stroops,
            });

        let frequent_cost = options
            .first()
            .map(|o| o.total_cost_stroops)
            .unwrap_or(best.total_cost_stroops);
        let savings_vs_frequent_pct = if frequent_cost > 0 {
            ((frequent_cost - best.total_cost_stroops) as f64 / frequent_cost as f64) * 100.0
        } else {
            0.0
        };

        CadenceOptimizationReport {
            entry_bytes,
            tier,
            protocol,
            horizon_days: horizon,
            tx_base_fee_stroops,
            recommended_interval_days: best.interval_days,
            recommended_total_stroops: best.total_cost_stroops,
            savings_vs_frequent_pct,
            options,
        }
    }
}
