# Critical-Component Maintainer Handoff Checklist

This checklist governs ownership transfers for critical PrediFi subsystems defined in `/.github/CODEOWNERS` so no production surface is left without verified review coverage, operational credentials, or incident readiness.

## Scoped Components & Owner Mapping

| Subsystem | Repository Scope | CODEOWNERS Team | Primary Runbooks |
| :--- | :--- | :--- | :--- |
| Soroban Contracts | `/contract/` | `@Web3Novalabs/contract-reviewers` | [runbooks/contract.md](./runbooks/contract.md), [SMART_CONTRACT_DEPLOYMENT_GUIDE.md](./SMART_CONTRACT_DEPLOYMENT_GUIDE.md) |
| Rust Backend & Indexer | `/backend/` | `@Web3Novalabs/backend-reviewers` | [runbooks/api.md](./runbooks/api.md), [runbooks/database.md](./runbooks/database.md), [runbooks/worker.md](./runbooks/worker.md) |
| Next.js Frontend | `/frontend/` | `@Web3Novalabs/frontend-reviewers` | [FRONTEND_FEATURES.md](./FRONTEND_FEATURES.md) |
| Cloud Infrastructure | `/terraform/`, `/docker/` | `@Web3Novalabs/infra-reviewers` | [runbooks/host.md](./runbooks/host.md), [../terraform/DRIFT.md](../terraform/DRIFT.md) |
| Destructive Migrations | `/docs/migrations/recovery/` | `@Web3Novalabs/backend-reviewers` + `@Web3Novalabs/infra-reviewers` | [MIGRATION_DEPLOYMENT_GUIDE.md](./MIGRATION_DEPLOYMENT_GUIDE.md) |
| CI & Security Policy | `/.github/`, `/SECURITY.md` | `@Web3Novalabs/maintainers` | [secret-rotation-procedure.md](./secret-rotation-procedure.md) |

## Ordered Handoff Checklist

### 1. Pre-Handoff Preparation (Outgoing & Incoming Maintainers)
- [ ] Confirm the incoming maintainer has write access to the repository and membership in the target GitHub team (GitHub silently ignores `CODEOWNERS` entries without write permission).
- [ ] Walk through open incidents, active pull requests, release blockers, and known operational risks for the component.
- [ ] Review the latest architecture decisions in [adr/README.md](./adr/README.md) and component invariants ([pool-lifecycle-invariants.md](./pool-lifecycle-invariants.md)).

### 2. Access, Secrets, and On-Chain Role Transfer
- [ ] Update `/.github/CODEOWNERS` via reviewed pull request and verify automatic review request assignment on a test draft PR.
- [ ] Rotate shared operational secrets and API tokens per [secret-rotation-procedure.md](./secret-rotation-procedure.md) whenever an outgoing maintainer is offboarding completely.
- [ ] For `/contract/` handoffs, verify Soroban multisig / `access-control` role assignments (`Admin`, `Operator`, `Oracle`) on testnet and mainnet manifests ([releases/staged-deployment-checklist.md](./releases/staged-deployment-checklist.md)).

### 3. Operational Readiness Verification
- [ ] Incoming maintainer executes a dry-run health and runbook check for the component ([runbooks/README.md](./runbooks/README.md)).
- [ ] Confirm alert routing and escalation contacts for the component's SLOs ([observability/slos.md](./observability/slos.md)).
- [ ] Record handoff completion date, outgoing owner, incoming owner, and PR links in the release/operations log.

## Failure Handling & Emergency Continuity

- **Unplanned Maintainer Unavailability:** If an outgoing maintainer is unreachable mid-handoff or during a release freeze, `@Web3Novalabs/maintainers` assumes temporary stewardship, freezes non-emergency merges to the affected path, and completes credential revocation/rotation immediately.
- **Silent CODEOWNERS Misconfiguration:** If a draft PR touching the transferred path does not automatically request review from the incoming owner, block handoff sign-off until repository write permissions and team slugs are corrected.
- **In-Flight Release Conflict:** Never transfer primary `/contract/` or `/terraform/` ownership during an active canary promotion or unverified database migration window; complete or roll back the release first.

## Compatibility Requirements

- Preserves existing branch protection, required status checks, and dual-approval rules for `/docs/migrations/recovery/`.
- Compatible with staged shadowing (overlapping outgoing and incoming owners in `CODEOWNERS` for one sprint before removing the outgoing owner).
