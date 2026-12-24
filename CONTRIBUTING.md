<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:48.482230
+ Revised: 	2026/12/24 03:21:19.203971
-->

Thank you for your interest in contributing.

---

## Table of Contents

- [Code of Conduct](#code-of-conduct)
- [Reporting Bugs](#reporting-bugs)
- [Suggesting Features](#suggesting-features)
- [Submitting Changes](#submitting-changes)
- [Code Style](#code-style)
- [Tests](#tests)
- [Commit Style](#commit-style)
- [License](#license)

---

## Code of Conduct

We expect all contributors to treat each other with respect. Harassment, discrimination, and bad-faith participation of any kind will not be tolerated.

---

## Reporting Bugs

Open an issue and include:

- A clear, descriptive title
- Step-by-step reproduction instructions
- Expected behaviour vs. actual behaviour
- Your environment (OS, relevant versions)

---

## Suggesting Features

Open an issue and include:

- The problem you are trying to solve
- Your proposed solution
- Alternatives you considered

---

## Submitting Changes

1. Fork the repository
2. Branch from `main`
3. Make your change
4. Run `bash packaging/ci.sh` (the checks CI runs: the format check, the lint, the [tests](#tests) and `cargo audit`)
5. Commit following the style below
6. Open a pull request against `main` and describe *why* the change is needed

One concern per PR — do not bundle unrelated changes.

---

## Code Style

Clippy enforces the limits in `clippy.toml`, and any warning fails CI:

- A function has at most 40 code lines, at most 4 parameters, and no `bool` parameters.
- A struct has at most 3 bools; nesting is at most 3 blocks deep.
- A module with children is `foo.rs` beside a `foo/` folder, never `foo/mod.rs`.
- A source file over 200 lines is reviewed for a split.

When a limit truly doesn't fit, write the exception beside the code with its reason:
`#[expect(clippy::too_many_lines, reason = "…")]`. `#[allow]` is refused.

Which crate may depend on which is in [the source tree decision](docs/design-decisions.md#adr-003-the-source-tree); a
test fails when one breaks it.

---

## Tests

They run on a real PostgreSQL 17, never on a mock: each test makes a database of its own and drops it. Stripe is a
stand-in server inside the tests, so no Stripe account is needed. Point `KARTRES_SERVER_TEST_DATABASE_URL` at a
server whose user may create databases, such as a throw-away one:

```sh
initdb -D /tmp/kartres-pg -U postgres -A trust
pg_ctl -D /tmp/kartres-pg -o "-p 55432 -c listen_addresses=localhost" -l /tmp/kartres-pg.log start
export KARTRES_SERVER_TEST_DATABASE_URL=postgres://postgres@localhost:55432/postgres
bash packaging/ci.sh            # format, lint, tests, cargo audit
bash packaging/ci.sh coverage   # the tests again, with the line gate; needs cargo-llvm-cov
pg_ctl -D /tmp/kartres-pg stop
```

`bash packaging/ci.sh scripts` checks the deployment scripts and units, on Linux only. GitHub runs every part for pull
requests and releases, not on each push; by hand, `gh workflow run ci.yml --ref <branch>`.

A change to a route changes its golden file in `contract/` and its entry in [docs/api.md](docs/api.md): a test compares
the three.

---

## Commit Style

Commits use a bracketed title line followed by a Conventional Commits body.

**Bracket table:**

| Bracket | Conventional type | Meaning |
|---------|-------------------|---------|
| `[A]` | `feat` | New feature |
| `[F]` | `fix` | Bug fix |
| `[R]` | `refactor` | Refactor — no behaviour change |
| `[D]` | `docs` | Documentation only |
| `[T]` | `test` | Add or update tests |
| `[C]` | `chore` | Maintenance, tooling, housekeeping |
| `[P]` | `perf` | Performance improvement |
| `[B]` | `build` | Build system or dependency change |
| `[S]` | `style` | Formatting — no code meaning change |

**Rules:**

- Title line: `[BRACKET] Short description` (≤ 72 chars, no trailing period)
- Body: Conventional Commits style with a lowercase imperative verb (`feat: add …`, `fix: handle …`); scope is optional
- Breaking changes: `feat!` / `fix!` in the body or a `BREAKING CHANGE:` footer
- Update [CHANGELOG.md](CHANGELOG.md) in the same commit
- Reference issues with `Closes #N` or `Refs #N` in the body

---

## License

This project is distributed under the [PayBack License (PBL) v2.0](LICENSE).

Contributing does not transfer copyright. Non-trivial contributions may entitle contributors to a revenue share, subject to being listed in `CONTRIBUTORS` and a quorum vote among existing contributors.

Personal and non-commercial use is free. Commercial use requires a revenue-share agreement per the PBL terms.
