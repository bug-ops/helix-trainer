# Contributing to Helix Trainer

Thank you for your interest in contributing! This document provides guidelines for contributing to the project.

## Development Workflow

We follow a strict PR-based workflow. All changes go through:

1. Feature branch from `main`
2. Local checks (format, lints, tests, docs)
3. Pull request with CI checks
4. Code review
5. Merge only when green

## Quick Start

```bash
# Clone repository
git clone https://github.com/bug-ops/helix-trainer.git
cd helix-trainer

# Create feature branch
git checkout -b feat/amazing-feature
```

You need Rust 1.98 or later, the nightly `rustfmt`, and [cargo-nextest](https://nexte.st/). On Linux, the `audio` feature also needs `libasound2-dev`; build without it using `--no-default-features`.

Branch names follow `feat/<issue>-<slug>`, `fix/<issue>-<slug>` or `chore/<slug>`.

## Pre-Commit Checks

> [!IMPORTANT]
> All PRs must pass these checks. CI enforces them automatically with zero tolerance for warnings.

**Always run before pushing:**

```bash
# 1. Format (requires nightly)
cargo +nightly fmt --check

# 2. Lints (zero warnings policy)
cargo clippy --all-targets --all-features --workspace -- -D warnings

# 3. Build without audio
cargo check --no-default-features --all-targets

# 4. Tests
cargo nextest run --workspace --all-features --lib --bins --tests
cargo test --doc

# 5. API documentation
RUSTFLAGS="-D warnings" RUSTDOCFLAGS="--deny rustdoc::broken_intra_doc_links" \
  cargo doc --no-deps --workspace --all-features

# 6. Dependency advisories and licenses (when dependencies change)
cargo deny check
```

Local builds deny compiler warnings, as CI does (`.cargo/config.toml`). While your work is in progress, downgrade them for one command:

```bash
cargo check --config 'build.warnings="warn"'
```

## CI

| Job | What it runs |
|-----|--------------|
| Test Suite | Tests on Linux, macOS and Windows; on Linux also doc tests, a benchmark compile check and day-boundary tests with `TZ=Pacific/Kiritimati` |
| Rustfmt | `cargo +nightly fmt -- --check` |
| Clippy | Clippy, a `--no-default-features` check and a compile check of the fuzz crate |
| Rustdoc | The documentation gate shown above |
| Security Audit | `cargo deny` for the workspace and the fuzz lockfile |
| Check MSRV | `cargo check --all-features` on the `rust-version` from `Cargo.toml` |
| Build | Release build on the three platforms |
| Coverage | `cargo llvm-cov`, uploaded to Codecov |
| Shellcheck | Runs when `scripts/install.sh` changes |

**CI Gate** summarizes them. Changes that touch no code, scenarios, locales, quests, manifests or CI files skip the heavy jobs.

GitHub Actions are pinned to full commit SHAs with the version in a trailing comment.

### Workflows that do not gate a PR

| Workflow | When | Run it locally |
|----------|------|----------------|
| Helix Differential | PRs touching the simulator, input or scenarios; weekly | See [Compare with Helix](docs/SCENARIOS_AND_QUESTS.md#compare-with-helix) |
| Fuzz | Weekly | `cargo +nightly fuzz run app_keys` (also `config_load`, `keymap_resolve`, `profile_load`) |
| Mutants | Weekly | `cargo mutants` (scope in `.cargo/mutants.toml`) |
| Miri | Weekly, in ten shards plus doc tests | `cargo +nightly miri nextest run --lib --no-default-features` |
| Security Audit | Weekly | `cargo deny check advisories` |
| Cross Image Digests | Weekly | Checks the image digests pinned in `Cross.toml` |

Fuzzing needs `cargo-fuzz`. A full local Miri run is very slow; `.github/workflows/miri.yml` lists the tests CI excludes.

## Project Layout

The library modules are layered: a module may depend only on modules in a lower layer. `src/layering_tests.rs` ranks every module and fails on a dependency on the same or a higher rank, so a new module needs a rank there. One row below can span several ranks.

| Layer (low to high) | Responsibility |
|---------------------|----------------|
| `grammar`, `limits`, `constants`, `numeric`, `time` | Shared leaf definitions |
| `ids`, `security` | Typed identifiers, input validation and errors |
| `helix` | Editor simulator over `helix-core`, key state machine (`helix::keys`) |
| `config` | Settings, scenario and quest loading, data directory |
| `learning`, `sound` | FSRS scheduling and review log; optional audio |
| `gamification` | Profile, XP, streaks, quests, achievements |
| `game`, `minigame` | Scenario sessions and arcade modes |
| `error`, `input`, `async_state` | Error types, Helix keymap overlay, async loading state |
| `ui` | State, key dispatch (`ui::key_dispatch`) and rendering |
| `data_loader` | Background loading at startup |

Other directories: `scenarios/` and `quests/` (compiled into the binary), `locales/` (all UI, quest and achievement text), `tests/`, `benches/`, `examples/` (developer tools, including `hx_differential` and `fsrs_model_eval`) and `fuzz/`. `specs/` holds the specification packages, indexed in [specs/MOC-specs.md](specs/MOC-specs.md).

## Code Style

- Follow idiomatic Rust patterns and keep functions focused
- Return errors instead of panicking: Clippy flags `unwrap` and `expect` outside tests
- Suppress a lint only with `#[expect(lint, reason = "...")]`; `#[allow]` is denied
- Add doc comments to public APIs (`missing_docs` is on)
- `unsafe` code is forbidden (`unsafe_code = "forbid"`)

## Commit Guidelines

We use [Conventional Commits](https://www.conventionalcommits.org/). Mark a breaking change with `!` or a `BREAKING CHANGE:` footer.

| Prefix | Purpose | Example |
|--------|---------|---------|
| `feat:` | New feature | `feat: add streak multiplier` |
| `fix:` | Bug fix | `fix: correct XP calculation` |
| `docs:` | Documentation | `docs: update installation guide` |
| `refactor:` | Code refactoring | `refactor: simplify command handler` |
| `perf:` | Performance | `perf: reduce review allocations` |
| `test:` | Add/update tests | `test: add fsrs scheduler tests` |
| `chore:` | Maintenance | `chore: update dependencies` |
| `ci:` | CI/CD changes | `ci: add ARM64 builds` |

## Pull Request Process

1. Ensure all checks pass locally
2. Add tests for new functionality
3. Add a one-line entry to the `[Unreleased]` section of [CHANGELOG.md](CHANGELOG.md), and mark breaking changes
4. Update documentation, and the matching package in `specs/` when you change behavior it describes
5. Write a clear PR description and link related issues
6. Wait for CI to pass and request review

## Adding Scenarios

Scenarios are defined in `scenarios/en/<category>/*.toml`:

```toml
[[scenarios]]
id = "unique_id"
name = "Human readable name"
description = "Clear description of what to achieve"

[scenarios.setup]
file_content = "initial text"
cursor_position = [0, 0]

[scenarios.target]
file_content = "initial text"
selection = [0, 0, 0, 8]

[scenarios.solution]
commands = ["w"]
description = "Press 'w' to select to the next word"

[scenarios.scoring]
optimal_count = 1
max_points = 100
tolerance = 0

[scenarios.metadata]
category = "movement"
difficulty = "beginner"
tags = ["word", "motion"]
commands_taught = ["w"]
```

The [authoring guide](docs/SCENARIOS_AND_QUESTS.md) covers every field, the completion rules, pinned views and quests. A new file must also be listed in `src/config/scenarios/embedded.rs`.

Run `cargo nextest run scenario` to validate all scenarios.

## README Demos

The animated terminal windows in `README.md` are recorded from the real binary, not edited by hand. After a visible UI change, record them again on Linux or macOS with [uv](https://docs.astral.sh/uv/) and the Fira Code font:

```bash
cargo build --release --no-default-features
uv run scripts/demo/record.py            # all demos, about a minute
uv run scripts/demo/record.py arcade     # one demo
```

The recorder uses a temporary `HOME`, so your own profile stays untouched. Pass `--font` and `--bold` if the font files are not in `~/Library/Fonts`.

## Testing

- All tests: `cargo nextest run`
- Specific test: `cargo nextest run test_name`
- With coverage: `cargo llvm-cov`

## Getting Help

- Open an [issue](https://github.com/bug-ops/helix-trainer/issues) for bugs or feature requests
- Check existing issues before creating new ones
- Report security problems as described in [SECURITY.md](SECURITY.md)

## License

By contributing, you agree that your contributions will be licensed under the MIT License.
