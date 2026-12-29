use crate::rent::{
    ProtocolVersion, RentCalculation, RestorationEstimate, StorageRentCalculator, StorageTier,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

/// Soroban Mainnet maximum compiled contract WASM upload size (64 KiB).
pub const SOROBAN_MAINNET_WASM_LIMIT_BYTES: usize = 65_536;

/// Utilization ratio (80%) above which a warning is raised for WASM binary size.
pub const SOROBAN_WASM_WARN_RATIO: f64 = 0.80;

/// Error encountered while reading or decoding a WebAssembly contract binary.
#[derive(Debug, Error)]
pub enum WasmInspectError {
    #[error("Failed to read WASM file `{0}`: {1}")]
    Io(String, std::io::Error),
    #[error("Invalid WebAssembly binary: {0}")]
    InvalidFormat(String),
}

/// Overall size compliance verdict against Soroban contract upload limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WasmBudgetStatus {
    Pass,
    Warn,
    ExceedsLimit,
}

/// Size summary of a single WebAssembly section.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmSectionSummary {
    pub id: u8,
    pub kind: String,
    pub custom_name: Option<String>,
    pub payload_bytes: usize,
}

/// Static instruction telemetry extracted from the WASM `Code` section.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WasmBytecodeStats {
    pub function_count: usize,
    pub total_bytecode_bytes: usize,
    pub total_opcodes: usize,
    pub loop_ops: usize,
    pub branch_ops: usize,
    pub call_ops: usize,
    pub memory_ops: usize,
}

/// Soroban-specific custom metadata extracted from `contractspecv0` / `contractenvmetav0` / `contractmetav0`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SorobanWasmMetadata {
    pub has_contract_spec: bool,
    pub contract_spec_bytes: usize,
    pub has_env_meta: bool,
    pub interface_protocol_version: Option<u32>,
    pub has_contract_meta: bool,
    pub contract_meta_bytes: usize,
}

/// Full static analysis, size-cap check, and storage-rent report for a compiled Soroban `.wasm` artifact.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmAnalysisReport {
    pub size_bytes: usize,
    pub limit_bytes: usize,
    pub utilization_pct: f64,
    pub status: WasmBudgetStatus,
    pub linear_memory_initial_pages: u32,
    pub linear_memory_max_pages: Option<u32>,
    pub exported_entrypoints: Vec<String>,
    pub host_imports_by_module: BTreeMap<String, usize>,
    pub total_imports: usize,
    pub sections: Vec<WasmSectionSummary>,
    pub bytecode: WasmBytecodeStats,
    pub soroban_metadata: SorobanWasmMetadata,
    /// Estimated Soroban host CPU cost for WASM parsing & instantiation.
    pub estimated_instantiate_cpu: u64,
    /// Persistent storage rent projection for storing the compiled WASM code entry.
    pub wasm_rent: RentCalculation,
    /// State archival restoration estimate for the compiled WASM code entry.
    pub wasm_restoration: RestorationEstimate,
}

struct BinaryCursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> BinaryCursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_u8(&mut self) -> Result<u8, WasmInspectError> {
        if self.pos >= self.data.len() {
            return Err(WasmInspectError::InvalidFormat(
                "unexpected end of WASM stream".to_string(),
            ));
        }
        let b = self.data[self.pos];
        self.pos += 1;
        Ok(b)
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], WasmInspectError> {
        if self.pos.saturating_add(len) > self.data.len() {
            return Err(WasmInspectError::InvalidFormat(format!(
                "section slice of {len} byte(s) exceeds binary length"
            )));
        }
        let slice = &self.data[self.pos..self.pos + len];
        self.pos += len;
        Ok(slice)
    }

    fn read_varuint32(&mut self) -> Result<u32, WasmInspectError> {
        let mut result: u32 = 0;
        let mut shift: u32 = 0;
        for _ in 0..5 {
            let byte = self.read_u8()?;
            result |= u32::from(byte & 0x7F) << shift;
            if (byte & 0x80) == 0 {
                return Ok(result);
            }
            shift += 7;
        }
        Err(WasmInspectError::InvalidFormat(
            "invalid LEB128 varuint32 encoding".to_string(),
        ))
    }

    fn read_name(&mut self) -> Result<String, WasmInspectError> {
        let len = self.read_varuint32()? as usize;
        let bytes = self.read_bytes(len)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }
}

fn section_kind_name(id: u8) -> &'static str {
    match id {
        0 => "Custom",
        1 => "Type",
        2 => "Import",
        3 => "Function",
        4 => "Table",
        5 => "Memory",
        6 => "Global",
        7 => "Export",
        8 => "Start",
        9 => "Element",
        10 => "Code",
        11 => "Data",
        12 => "DataCount",
        _ => "Unknown",
    }
}

fn soroban_module_label(module: &str) -> String {
    match module {
        "c" => "c (context)".to_string(),
        "i" => "i (int)".to_string(),
        "m" => "m (map)".to_string(),
        "v" => "v (vec)".to_string(),
        "l" => "l (ledger/storage)".to_string(),
        "a" => "a (auth)".to_string(),
        "b" => "b (bytes/buf)".to_string(),
        "d" => "d (crypto)".to_string(),
        "x" => "x (call)".to_string(),
        "t" => "t (address)".to_string(),
        other => other.to_string(),
    }
}

fn is_internal_wasm_export(name: &str) -> bool {
    name == "memory" || name == "_" || name.starts_with("__") || name.starts_with("spec_entry_")
}

fn parse_env_meta_protocol(payload: &[u8]) -> Option<u32> {
    // Soroban `contractenvmetav0` XDR layout:
    // 4-byte discriminant `SCEnvMetaKind::InterfaceVersion = 0` followed by big-endian u32 protocol.
    if payload.len() >= 8 {
        let kind = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
        if kind == 0 {
            return Some(u32::from_be_bytes([
                payload[4], payload[5], payload[6], payload[7],
            ]));
        }
    }
    None
}

fn parse_import_section(
    payload: &[u8],
    by_module: &mut BTreeMap<String, usize>,
) -> Result<usize, WasmInspectError> {
    let mut cur = BinaryCursor::new(payload);
    let count = cur.read_varuint32()? as usize;
    for _ in 0..count {
        let module = cur.read_name()?;
        let _field = cur.read_name()?;
        let kind = cur.read_u8()?;
        match kind {
            0x00 => {
                // Function type index
                let _ = cur.read_varuint32()?;
            }
            0x01 => {
                // Table: elemtype + limits
                let _ = cur.read_u8()?;
                let flags = cur.read_u8()?;
                let _ = cur.read_varuint32()?;
                if flags & 0x01 != 0 {
                    let _ = cur.read_varuint32()?;
                }
            }
            0x02 => {
                // Memory: limits
                let flags = cur.read_u8()?;
                let _ = cur.read_varuint32()?;
                if flags & 0x01 != 0 {
                    let _ = cur.read_varuint32()?;
                }
            }
            0x03 => {
                // Global: valtype + mutability
                let _ = cur.read_u8()?;
                let _ = cur.read_u8()?;
            }
            _ => {
                return Err(WasmInspectError::InvalidFormat(format!(
                    "unknown WASM import kind 0x{kind:02x}"
                )));
            }
        }
        *by_module.entry(soroban_module_label(&module)).or_insert(0) += 1;
    }
    Ok(count)
}

fn parse_memory_section(payload: &[u8]) -> Result<(u32, Option<u32>), WasmInspectError> {
    let mut cur = BinaryCursor::new(payload);
    let count = cur.read_varuint32()?;
    if count == 0 {
        return Ok((0, None));
    }
    let flags = cur.read_u8()?;
    let initial = cur.read_varuint32()?;
    let max = if flags & 0x01 != 0 {
        Some(cur.read_varuint32()?)
    } else {
        None
    };
    Ok((initial, max))
}

fn parse_export_section(payload: &[u8]) -> Result<Vec<String>, WasmInspectError> {
    let mut cur = BinaryCursor::new(payload);
    let count = cur.read_varuint32()? as usize;
    let mut entrypoints = Vec::new();
    for _ in 0..count {
        let name = cur.read_name()?;
        let kind = cur.read_u8()?;
        let _index = cur.read_varuint32()?;
        // Kind 0x00 = exported function
        if kind == 0x00 && !is_internal_wasm_export(&name) {
            entrypoints.push(name);
        }
    }
    Ok(entrypoints)
}

fn parse_code_section(payload: &[u8]) -> Result<WasmBytecodeStats, WasmInspectError> {
    let mut cur = BinaryCursor::new(payload);
    let func_count = cur.read_varuint32()? as usize;
    let mut stats = WasmBytecodeStats {
        function_count: func_count,
        ..Default::default()
    };

    for _ in 0..func_count {
        let body_size = cur.read_varuint32()? as usize;
        let body = cur.read_bytes(body_size)?;
        let mut body_cur = BinaryCursor::new(body);
        let local_decls = body_cur.read_varuint32()? as usize;
        for _ in 0..local_decls {
            let _count = body_cur.read_varuint32()?;
            let _val_type = body_cur.read_u8()?;
        }

        let code_slice = &body[body_cur.pos..];
        stats.total_bytecode_bytes += code_slice.len();

        // Lightweight instruction scanner over raw bytecode bytes for cost profiling.
        // Tracks control flow (loops, branches), function calls, and linear memory accesses.
        let mut i = 0usize;
        while i < code_slice.len() {
            let op = code_slice[i];
            stats.total_opcodes += 1;
            match op {
                0x03 => stats.loop_ops += 1,
                0x0c..=0x0e => stats.branch_ops += 1,
                0x10 | 0x11 => stats.call_ops += 1,
                0x28..=0x3e => stats.memory_ops += 1,
                _ => {}
            }
            i += 1;
        }
    }

    Ok(stats)
}

impl WasmAnalysisReport {
    /// Inspect a compiled `.wasm` file from disk.
    pub fn inspect_file<P: AsRef<Path>>(
        path: P,
        protocol: ProtocolVersion,
        limit_bytes: usize,
    ) -> Result<Self, WasmInspectError> {
        let p = path.as_ref();
        let bytes =
            std::fs::read(p).map_err(|e| WasmInspectError::Io(p.display().to_string(), e))?;
        Self::inspect_bytes(&bytes, protocol, limit_bytes)
    }

    /// Inspect raw WebAssembly v1 binary bytes.
    pub fn inspect_bytes(
        bytes: &[u8],
        protocol: ProtocolVersion,
        limit_bytes: usize,
    ) -> Result<Self, WasmInspectError> {
        if bytes.len() < 8 {
            return Err(WasmInspectError::InvalidFormat(
                "file is shorter than 8-byte WASM header".to_string(),
            ));
        }
        if &bytes[0..4] != b"\0asm" {
            return Err(WasmInspectError::InvalidFormat(
                "missing `\\0asm` WebAssembly magic header".to_string(),
            ));
        }
        let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        if version != 1 {
            return Err(WasmInspectError::InvalidFormat(format!(
                "unsupported WebAssembly version {version} (expected 1)"
            )));
        }

        let mut cur = BinaryCursor::new(&bytes[8..]);
        let mut sections = Vec::new();
        let mut host_imports_by_module = BTreeMap::new();
        let mut total_imports = 0usize;
        let mut exported_entrypoints = Vec::new();
        let mut linear_memory_initial_pages = 0u32;
        let mut linear_memory_max_pages = None;
        let mut bytecode = WasmBytecodeStats::default();
        let mut soroban_metadata = SorobanWasmMetadata::default();

        while cur.remaining() > 0 {
            let section_id = cur.read_u8()?;
            let section_len = cur.read_varuint32()? as usize;
            let payload = cur.read_bytes(section_len)?;

            let mut custom_name = None;

            match section_id {
                0 => {
                    let mut c = BinaryCursor::new(payload);
                    if let Ok(name) = c.read_name() {
                        let body = &payload[c.pos..];
                        match name.as_str() {
                            "contractspecv0" => {
                                soroban_metadata.has_contract_spec = true;
                                soroban_metadata.contract_spec_bytes += body.len();
                            }
                            "contractenvmetav0" => {
                                soroban_metadata.has_env_meta = true;
                                if let Some(proto) = parse_env_meta_protocol(body) {
                                    soroban_metadata.interface_protocol_version = Some(proto);
                                }
                            }
                            "contractmetav0" => {
                                soroban_metadata.has_contract_meta = true;
                                soroban_metadata.contract_meta_bytes += body.len();
                            }
                            _ => {}
                        }
                        custom_name = Some(name);
                    }
                }
                2 => {
                    total_imports += parse_import_section(payload, &mut host_imports_by_module)?;
                }
                5 => {
                    let (init_pages, max_pages) = parse_memory_section(payload)?;
                    linear_memory_initial_pages = init_pages;
                    linear_memory_max_pages = max_pages;
                }
                7 => {
                    exported_entrypoints.extend(parse_export_section(payload)?);
                }
                10 => {
                    bytecode = parse_code_section(payload)?;
                }
                _ => {}
            }

            sections.push(WasmSectionSummary {
                id: section_id,
                kind: section_kind_name(section_id).to_string(),
                custom_name,
                payload_bytes: section_len,
            });
        }

        let size_bytes = bytes.len();
        let effective_limit = limit_bytes.max(1);
        let utilization_pct = (size_bytes as f64 / effective_limit as f64) * 100.0;
        let status = if size_bytes > effective_limit {
            WasmBudgetStatus::ExceedsLimit
        } else if (size_bytes as f64 / effective_limit as f64) >= SOROBAN_WASM_WARN_RATIO {
            WasmBudgetStatus::Warn
        } else {
            WasmBudgetStatus::Pass
        };

        // Static Soroban host instantiation cost heuristic (calibrated to host Wasm parsing & linear memory setup):
        // base 120k insns + 28 insns/byte of WASM + 4k/function + 2k/import + 6k/initial memory page.
        let estimated_instantiate_cpu = 120_000u64
            + (size_bytes as u64 * 28)
            + (bytecode.function_count as u64 * 4_000)
            + (total_imports as u64 * 2_000)
            + (u64::from(linear_memory_initial_pages) * 6_000);

        let rent_calc = StorageRentCalculator::default();
        let wasm_rent = rent_calc.project_rent(size_bytes, StorageTier::Persistent, 518_400);
        let wasm_restoration = rent_calc.project_restoration(size_bytes, protocol);

        Ok(Self {
            size_bytes,
            limit_bytes: effective_limit,
            utilization_pct,
            status,
            linear_memory_initial_pages,
            linear_memory_max_pages,
            exported_entrypoints,
            host_imports_by_module,
            total_imports,
            sections,
            bytecode,
            soroban_metadata,
            estimated_instantiate_cpu,
            wasm_rent,
            wasm_restoration,
        })
    }

    /// Render a GitHub-flavored Markdown report for pull request reviews.
    pub fn render_markdown(&self) -> String {
        let verdict = match self.status {
            WasmBudgetStatus::Pass => "✅ PASS",
            WasmBudgetStatus::Warn => "⚠️ NEAR LIMIT (>80%)",
            WasmBudgetStatus::ExceedsLimit => "❌ EXCEEDS LIMIT",
        };
        let mut out = String::new();
        out.push_str("## 🧩 Soroban WASM Binary Analysis\n\n");
        out.push_str("| Metric | Value |\n|---|---|\n");
        out.push_str(&format!(
            "| Binary Size | **{} B** / {} B ({:.1}%) — {} |\n",
            self.size_bytes, self.limit_bytes, self.utilization_pct, verdict
        ));
        out.push_str(&format!(
            "| Exported Entrypoints | {} (`{}`) |\n",
            self.exported_entrypoints.len(),
            if self.exported_entrypoints.is_empty() {
                "none".to_string()
            } else {
                self.exported_entrypoints.join("`, `")
            }
        ));
        out.push_str(&format!(
            "| Functions / Bytecode | {} fn(s), {} B |\n",
            self.bytecode.function_count, self.bytecode.total_bytecode_bytes
        ));
        out.push_str(&format!(
            "| Host Imports | {} across {} module(s) |\n",
            self.total_imports,
            self.host_imports_by_module.len()
        ));
        out.push_str(&format!(
            "| Linear Memory | {} page(s) ({} KiB initial) |\n",
            self.linear_memory_initial_pages,
            self.linear_memory_initial_pages * 64
        ));
        out.push_str(&format!(
            "| Est. VM Instantiation CPU | {} insns |\n",
            self.estimated_instantiate_cpu
        ));
        out.push_str(&format!(
            "| Persistent Code Rent (365d) | {} stroops |\n",
            self.wasm_rent.rent_365_days_stroops
        ));
        out.push_str(&format!(
            "| Restoration Fee ({:?}) | {} stroops |\n",
            self.wasm_restoration.protocol, self.wasm_restoration.total_fee_stroops
        ));
        out
    }
}

/// Byte delta for a single WebAssembly section between two builds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmSectionDelta {
    pub label: String,
    pub baseline_bytes: usize,
    pub current_bytes: usize,
    pub delta_bytes: i64,
}

/// Side-by-side binary bloat, export, host-import, and rent diff between two compiled `.wasm` builds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmDiffReport {
    pub baseline_size_bytes: usize,
    pub current_size_bytes: usize,
    pub size_delta_bytes: i64,
    pub size_delta_pct: f64,
    pub limit_bytes: usize,
    pub current_utilization_pct: f64,
    pub section_deltas: Vec<WasmSectionDelta>,
    pub added_exports: Vec<String>,
    pub removed_exports: Vec<String>,
    pub import_module_deltas: BTreeMap<String, i64>,
    pub instantiate_cpu_delta: i64,
    pub rent_365d_delta_stroops: i64,
    pub max_growth_bytes: Option<usize>,
    pub exceeds_growth_limit: bool,
}

impl WasmDiffReport {
    /// Compare a baseline and current [`WasmAnalysisReport`].
    pub fn compare(
        baseline: &WasmAnalysisReport,
        current: &WasmAnalysisReport,
        max_growth_bytes: Option<usize>,
    ) -> Self {
        let size_delta_bytes = current.size_bytes as i64 - baseline.size_bytes as i64;
        let size_delta_pct = if baseline.size_bytes == 0 {
            if current.size_bytes > 0 {
                100.0
            } else {
                0.0
            }
        } else {
            (size_delta_bytes as f64 / baseline.size_bytes as f64) * 100.0
        };

        let mut base_secs: BTreeMap<String, usize> = BTreeMap::new();
        for s in &baseline.sections {
            let label = match &s.custom_name {
                Some(name) => format!("Custom({name})"),
                None => s.kind.clone(),
            };
            *base_secs.entry(label).or_insert(0) += s.payload_bytes;
        }
        let mut curr_secs: BTreeMap<String, usize> = BTreeMap::new();
        for s in &current.sections {
            let label = match &s.custom_name {
                Some(name) => format!("Custom({name})"),
                None => s.kind.clone(),
            };
            *curr_secs.entry(label).or_insert(0) += s.payload_bytes;
        }

        let mut all_sec_labels: Vec<String> = base_secs.keys().cloned().collect();
        for k in curr_secs.keys() {
            if !all_sec_labels.contains(k) {
                all_sec_labels.push(k.clone());
            }
        }
        all_sec_labels.sort();

        let section_deltas: Vec<WasmSectionDelta> = all_sec_labels
            .into_iter()
            .map(|label| {
                let b = *base_secs.get(&label).unwrap_or(&0);
                let c = *curr_secs.get(&label).unwrap_or(&0);
                WasmSectionDelta {
                    label,
                    baseline_bytes: b,
                    current_bytes: c,
                    delta_bytes: c as i64 - b as i64,
                }
            })
            .collect();

        let added_exports: Vec<String> = current
            .exported_entrypoints
            .iter()
            .filter(|e| !baseline.exported_entrypoints.contains(e))
            .cloned()
            .collect();
        let removed_exports: Vec<String> = baseline
            .exported_entrypoints
            .iter()
            .filter(|e| !current.exported_entrypoints.contains(e))
            .cloned()
            .collect();

        let mut import_module_deltas = BTreeMap::new();
        let mut all_mods: Vec<String> = baseline.host_imports_by_module.keys().cloned().collect();
        for k in current.host_imports_by_module.keys() {
            if !all_mods.contains(k) {
                all_mods.push(k.clone());
            }
        }
        for m in all_mods {
            let b = *baseline.host_imports_by_module.get(&m).unwrap_or(&0) as i64;
            let c = *current.host_imports_by_module.get(&m).unwrap_or(&0) as i64;
            if c != b {
                import_module_deltas.insert(m, c - b);
            }
        }

        let instantiate_cpu_delta =
            current.estimated_instantiate_cpu as i64 - baseline.estimated_instantiate_cpu as i64;
        let rent_365d_delta_stroops =
            current.wasm_rent.rent_365_days_stroops - baseline.wasm_rent.rent_365_days_stroops;

        let exceeds_growth_limit = max_growth_bytes
            .is_some_and(|max| size_delta_bytes > max as i64)
            || current.status == WasmBudgetStatus::ExceedsLimit;

        Self {
            baseline_size_bytes: baseline.size_bytes,
            current_size_bytes: current.size_bytes,
            size_delta_bytes,
            size_delta_pct,
            limit_bytes: current.limit_bytes,
            current_utilization_pct: current.utilization_pct,
            section_deltas,
            added_exports,
            removed_exports,
            import_module_deltas,
            instantiate_cpu_delta,
            rent_365d_delta_stroops,
            max_growth_bytes,
            exceeds_growth_limit,
        }
    }

    /// Render the WASM build comparison as a GitHub PR comment Markdown report.
    pub fn render_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str("## 🧩 Soroban WASM Build Diff\n\n");
        out.push_str("| Metric | Baseline | Current | Delta |\n|---|---|---|---|\n");
        out.push_str(&format!(
            "| Binary Size | {} B | {} B ({:.1}% of {} B) | {:+} B ({:+.2}%) |\n",
            self.baseline_size_bytes,
            self.current_size_bytes,
            self.current_utilization_pct,
            self.limit_bytes,
            self.size_delta_bytes,
            self.size_delta_pct
        ));
        out.push_str(&format!(
            "| Est. Instantiate CPU | — | — | {:+} insns |\n",
            self.instantiate_cpu_delta
        ));
        out.push_str(&format!(
            "| 365d Persistent Code Rent | — | — | {:+} stroops |\n\n",
            self.rent_365d_delta_stroops
        ));

        out.push_str("### Section Deltas\n\n");
        out.push_str("| Section | Baseline (B) | Current (B) | Delta (B) |\n|---|---|---|---|\n");
        for s in &self.section_deltas {
            out.push_str(&format!(
                "| `{}` | {} | {} | {:+} |\n",
                s.label, s.baseline_bytes, s.current_bytes, s.delta_bytes
            ));
        }

        if !self.added_exports.is_empty() || !self.removed_exports.is_empty() {
            out.push_str("\n### Exported Entrypoints Changed\n\n");
            if !self.added_exports.is_empty() {
                out.push_str(&format!(
                    "- **Added**: `{}`\n",
                    self.added_exports.join("`, `")
                ));
            }
            if !self.removed_exports.is_empty() {
                out.push_str(&format!(
                    "- **Removed**: `{}`\n",
                    self.removed_exports.join("`, `")
                ));
            }
        }
        out
    }
}

/// Helper to construct a minimal valid Soroban-shaped WASM binary in memory (useful for tests
/// without committing opaque binary fixtures).
pub fn build_synthetic_soroban_wasm(
    exports: &[&str],
    imports: &[(&str, &str)],
    code_body_bytes: &[u8],
    interface_protocol: u32,
) -> Vec<u8> {
    fn push_leb_u32(out: &mut Vec<u8>, mut val: u32) {
        loop {
            let mut byte = (val & 0x7F) as u8;
            val >>= 7;
            if val != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if val == 0 {
                break;
            }
        }
    }

    fn push_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
        out.push(id);
        push_leb_u32(out, payload.len() as u32);
        out.extend_from_slice(payload);
    }

    let mut wasm = Vec::new();
    wasm.extend_from_slice(b"\0asm");
    wasm.extend_from_slice(&1u32.to_le_bytes());

    // Type section: 1 empty func type `() -> ()`
    push_section(&mut wasm, 1, &[1, 0x60, 0, 0]);

    // Import section
    if !imports.is_empty() {
        let mut imp = Vec::new();
        push_leb_u32(&mut imp, imports.len() as u32);
        for (module, field) in imports {
            push_leb_u32(&mut imp, module.len() as u32);
            imp.extend_from_slice(module.as_bytes());
            push_leb_u32(&mut imp, field.len() as u32);
            imp.extend_from_slice(field.as_bytes());
            imp.push(0x00); // func import
            imp.push(0x00); // type index 0
        }
        push_section(&mut wasm, 2, &imp);
    }

    // Function section: one defined function per export
    let fn_count = exports.len().max(1);
    let mut fns = Vec::new();
    push_leb_u32(&mut fns, fn_count as u32);
    fns.extend(std::iter::repeat_n(0x00, fn_count));
    push_section(&mut wasm, 3, &fns);

    // Memory section: 1 memory, initial=16 pages, max=64 pages
    let mut mem = Vec::new();
    push_leb_u32(&mut mem, 1);
    mem.push(0x01); // has max
    push_leb_u32(&mut mem, 16);
    push_leb_u32(&mut mem, 64);
    push_section(&mut wasm, 5, &mem);

    // Export section
    let mut exp = Vec::new();
    push_leb_u32(&mut exp, (exports.len() + 1) as u32);
    push_leb_u32(&mut exp, 6);
    exp.extend_from_slice(b"memory");
    exp.push(0x02); // memory export
    push_leb_u32(&mut exp, 0);
    for (idx, name) in exports.iter().enumerate() {
        push_leb_u32(&mut exp, name.len() as u32);
        exp.extend_from_slice(name.as_bytes());
        exp.push(0x00); // func export
        push_leb_u32(&mut exp, (imports.len() + idx) as u32);
    }
    push_section(&mut wasm, 7, &exp);

    // Code section
    let mut code = Vec::new();
    push_leb_u32(&mut code, fn_count as u32);
    for _ in 0..fn_count {
        let mut body = Vec::new();
        body.push(0x00); // 0 local declarations
        body.extend_from_slice(code_body_bytes);
        body.push(0x0b); // end
        push_leb_u32(&mut code, body.len() as u32);
        code.extend_from_slice(&body);
    }
    push_section(&mut wasm, 10, &code);

    // Custom section: contractenvmetav0 (XDR InterfaceVersion + protocol)
    let mut env_meta = Vec::new();
    let meta_name = b"contractenvmetav0";
    push_leb_u32(&mut env_meta, meta_name.len() as u32);
    env_meta.extend_from_slice(meta_name);
    env_meta.extend_from_slice(&0u32.to_be_bytes()); // SCEnvMetaKind::InterfaceVersion
    env_meta.extend_from_slice(&interface_protocol.to_be_bytes());
    env_meta.extend_from_slice(&0u32.to_be_bytes()); // pre_release
    push_section(&mut wasm, 0, &env_meta);

    // Custom section: contractspecv0
    let mut spec = Vec::new();
    let spec_name = b"contractspecv0";
    push_leb_u32(&mut spec, spec_name.len() as u32);
    spec.extend_from_slice(spec_name);
    spec.extend_from_slice(&[0u8; 32]);
    push_section(&mut wasm, 0, &spec);

    wasm
}
