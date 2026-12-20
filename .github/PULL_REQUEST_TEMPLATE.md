## Summary

- **Scope**: <!-- e.g. crates/a16-hw, crates/a16-perf, crates/a16-app, crates/mygiga-installer, docs -->
- **Motivation & Change**:

## Hardware & Safety Verification Checklist

- [ ] Read [CONTRIBUTING.md](../CONTRIBUTING.md) and [docs/architecture.md](../docs/architecture.md)
- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes with **0 warnings**
- [ ] `cargo test --workspace` passes (zero host hardware/registry mutations during automated tests)
- [ ] Standalone installer passes `cargo clippy` and `cargo test` (`--manifest-path crates/mygiga-installer/Cargo.toml`)
- [ ] Newly added/refactored production files stay within the `<= 700` lines modularity budget with English `//!` module doc headers
- [ ] Zero console window flashes (`.creation_flags(0x08000000)` / `CREATE_NO_WINDOW`) and Intel UHD iGPU affinity preserved (`RTX 5060` stays in `D3cold` sleep)
- [ ] Thermal EC fan `Drop` failsafe (`>= 85 °C` -> `>= 80%`, `>= 90 °C` -> `100%`), crash-safe OC bounds, and `.bak` GiMATE backup invariants preserved
- [ ] Zero secrets, private keys, or credentials included in the diff; contribution licensed under [LICENSE](../LICENSE) (`PolyForm-Noncommercial-1.0.0`)
