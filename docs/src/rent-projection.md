# Storage Rent Projection & State Archival

Soroban incorporates state archival: ledger entries expire if their Time-To-Live (TTL) is not actively renewed. Entries that become archived incur restoration fees, while live entries require retention rent.

## Calculating Retention Rent

Estimate storage costs over 30, 90, and 365-day horizons:

```bash
soroban-bench rent --bytes 2048 --tier persistent --ttl 100000 --protocol 21
```

### Storage Tiers

- **Persistent**: Long-lived data (balances, ownership records, vaults). Must be renewed or restored.
- **Instance**: Bound to the contract instance lifecycle.
- **Temporary**: Ephemeral data automatically reclaimed after TTL without archival fees.

## Protocol 20 vs 21 vs 22 vs 23 State Archival

Stellar Protocol upgrades iteratively reduce restoration and footprint overhead (including Protocol 23 CAP-0062 / CAP-0066 live state archival optimizations):

```bash
soroban-bench rent --bytes 4096 --protocol 23 --format json
```

## Multi-Entry Storage Portfolio Forecasting

Forecast aggregate rent and worst-case restoration fees across every storage tier of a production protocol using a TOML or JSON portfolio manifest:

```bash
soroban-bench rent --portfolio examples/storage_portfolio.toml --protocol 23
soroban-bench rent --portfolio examples/storage_portfolio.toml --protocol 23 --format csv > rent.csv
```

## TTL Renewal Cadence Optimizer (`--optimize`)

Extending TTL too frequently wastes transaction inclusion fees; extending too rarely risks archival restoration fees. Compare 7d, 14d, 30d, 60d, 90d, 180d, and 365d renewal schedules over any planning horizon:

```bash
soroban-bench rent --bytes 2048 --tier persistent --protocol 23 --optimize --horizon-days 365
soroban-bench rent --bytes 2048 --tier persistent --protocol 23 --optimize --format csv
```

The calculator compares base restoration fees and per-byte dynamic charges across Instance, Persistent, and Temporary tiers (assigning `0` restoration cost to Temporary entries since they expire without archival) and reports totals in both stroops and XLM.
