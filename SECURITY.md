# Security Policy

## Supported Versions

Only the latest minor release line receives security fixes.

| Version | Supported |
|---------|-----------|
| 0.7.x   | Yes |
| < 0.7   | No |

## Reporting a Vulnerability

> [!CAUTION]
> **Do NOT open public GitHub issues for security vulnerabilities.**

To report a security vulnerability:

1. Open a private security advisory via GitHub (Settings → Security → Advisories)
2. Or email the maintainers directly

Include:

- Description of the vulnerability
- Steps to reproduce
- Potential impact
- Suggested fix (if available)

We will respond within 48 hours.

## Security Guarantees

### What We Protect

- **No first-party `unsafe` code** — `unsafe_code = "forbid"` in the `Cargo.toml` lints table; third-party dependencies are outside this guarantee
- **Path validation for scenario and quest files** — directory loaders canonicalize paths and check them against an allow-list
- **Bounded file reads** — every file read into memory (profile, profile lock, config, keymap, scenario and quest files) goes through a size-capped reader that rejects non-regular files such as FIFOs and device nodes
- **Local-only data** — No network, no telemetry, no cloud sync
- **Owner-only persisted data** — on Unix the data directory is created `0700` and files `0600`; other platforms use process defaults
- **Atomic saves** — profile and config files are replaced atomically, and an unreadable profile is backed up instead of overwritten
- **Bounded editing** — the edited document is capped at 1,000,000 characters and one macro replay at 10,000 operations

### Implemented Protections

| Protection | Implementation |
|------------|----------------|
| Path traversal | Canonical path validation in the scenario and quest directory loaders |
| Content limits | Size-capped reads, scenario count and field length limits |
| Input validation | Scenario, quest and keymap fields validated at load time |
| Error handling | User-facing errors are sanitized and carry no file paths |
| Pasted text | Ignored with a notice on Linux and macOS, so a paste is not run as commands; on Windows it still arrives as key presses |
| Dependencies | `cargo deny check` (advisories, licenses, bans and sources) in CI; advisories also weekly |
| CI supply chain | GitHub Actions pinned to commit SHAs and cross images to digests |

## For Users

1. **Only load scenarios from trusted sources**
2. **Run with standard user privileges** (never as root)
3. **Verify downloads** via SHA256 checksums
4. **Keep updated** — use latest release

### Recommended Permissions

```bash
chmod 755 helix-trainer
chmod 700 ~/.config/helix-trainer/   # Linux and macOS
```

## For Contributors

> [!IMPORTANT]
> All code must pass `cargo clippy --all-targets --all-features -- -D warnings` and `cargo deny check`.

Requirements:

- Validate all user input
- Sanitize file paths
- Use `?` operator instead of `.unwrap()`
- Add security tests for new features
- No secrets in commits

## Known Limitations

1. **Bundled scenarios** — Scenarios and quests are compiled into the binary; the directory loaders exist for development and are not reachable from the shipped application
2. **Keymap file** — The optional Helix `config.toml` keymap is read from the user's own config directory without an allow-list check (size-capped, regular files only)
3. **Terminal I/O** — Raw mode requires terminal access
4. **User Data** — The profile, config and practice log are stored unencrypted in `~/.config/helix-trainer/` on Linux and macOS, and in `helix-trainer/` under `%AppData%` on Windows
5. **Syntax highlighter** — `syntect` uses the pure-Rust `regex-fancy` backend (`fancy-regex`), so no C regex library is linked; `fancy-regex` is a backtracking engine, but it only matches syntect's bundled syntax definitions against scenario content compiled into the binary and text typed in the trainer's own editor

## CI Security Checks

Every PR that changes code, manifests or CI configuration runs:

- `cargo clippy --all-targets --all-features -- -D warnings`
- `cargo deny check`, plus an advisory check of the fuzz crate lockfile
- The test suite

Advisories are also checked every week, so a new one surfaces without a code change. `deny.toml` lists the ignored advisories and the reason for each.

## Resources

- [Rust Security Guidelines](https://anssi-fr.github.io/rust-guide/)
- [cargo-audit](https://crates.io/crates/cargo-audit)
- [cargo-deny](https://crates.io/crates/cargo-deny)
