# Automated Architecture Diagram Freshness Checks

This document specifies the automated freshness check (`scripts/check-architecture-freshness.mjs`) that prevents `docs/ARCHITECTURE_OVERVIEW.md` and its component diagrams from drifting behind the repository structure.

## Scoped Behavior

- **Workspace-to-Diagram Verification:** Verifies that every core subsystem (`contract/contracts/*`, `backend/src`, `frontend/app`, `terraform`) exists on disk and is represented in [ARCHITECTURE_OVERVIEW.md](./ARCHITECTURE_OVERVIEW.md).
- **Crate Discovery Guard:** Automatically enumerates `contract/contracts/*` so adding or renaming a Soroban crate without updating the architecture overview fails validation immediately.
- **Deterministic Read-Only Execution:** Uses only Node.js built-in modules (`node:fs`, `node:path`) with zero external network calls or build artifacts required.

## Usage

```bash
node scripts/check-architecture-freshness.mjs
```

## Failure Handling

- **Missing Document or Section:** Exits with code `1` and prints each missing heading so authors can restore required architectural views.
- **Stale or Undocumented Component Path:** Exits with code `1` listing every stale path or newly added crate in `contract/contracts/` that must be added to the layout tree and system diagram in `docs/ARCHITECTURE_OVERVIEW.md`.

## Compatibility Requirements

- **Runtime:** Compatible with Node.js `>= 18` across Linux, macOS, and Windows (ESM `.mjs` matching existing `scripts/*.mjs` validators).
- **CI Integration:** Safe to invoke in pre-commit hooks or read-only documentation validation jobs without modifying any tracked files.
