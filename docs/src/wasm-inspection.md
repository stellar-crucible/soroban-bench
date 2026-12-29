# WASM Binary Inspection & Size Cap Analysis

Soroban Mainnet enforces a strict **64 KiB (65,536 bytes)** compiled contract upload limit, and every byte of contract bytecode increases persistent storage rent and VM instantiation CPU instructions.

`soroban-bench wasm` includes a zero-dependency, pure-Rust WebAssembly v1 binary parser tailored to Soroban contracts:

```bash
soroban-bench wasm target/wasm32-unknown-unknown/release/my_contract.wasm --protocol 23
```

## What It Extracts

1. **64 KiB Upload Limit Gate**: Reports exact binary size, utilization percentage, and fails CI (`exit 1`) if the binary exceeds `--max-bytes` (default `65536`, warning threshold at `80%`).
2. **Soroban Custom Metadata**: Decodes `contractenvmetav0` (extracting the Soroban interface protocol version), `contractspecv0`, and `contractmetav0`.
3. **Exported Entrypoints**: Lists all public Soroban contract entrypoints (filtering internal WASM runtime symbols like `memory` and `__heap_base`).
4. **Host Import Inventory**: Categorizes imported Soroban host functions by module (`l` ledger/storage, `a` auth, `d` crypto, `m` map, `v` vec, `b` bytes, `c` context, `x` call).
5. **Static Bytecode Telemetry & Rent**: Scans the `Code` section for function count, loops, branches, calls, and memory operations, estimates VM instantiation CPU overhead, and projects 365-day Persistent code storage rent plus Protocol 20–23 restoration fees.

## Comparing Two Compiled Builds (`wasm-diff`)

Catch binary bloat section-by-section between `main` and a pull request, inspect newly added/removed exported entrypoints and host imports, and fail CI if binary growth exceeds a byte cap:

```bash
soroban-bench wasm-diff \
  --baseline main_contract.wasm \
  --current pr_contract.wasm \
  --max-growth-bytes 2048 \
  --format markdown
```

## Output Formats

```bash
# GitHub PR comment table
soroban-bench wasm contract.wasm --format markdown

# Machine-readable JSON for dashboards
soroban-bench wasm contract.wasm --format json
```
