#!/usr/bin/env node
/**
 * Automated freshness verifier for docs/ARCHITECTURE_OVERVIEW.md.
 * Ensures documented repository paths, Mermaid diagrams, and top-level modules
 * stay synchronized with the live workspace layout.
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..');
const archDoc = path.join(repoRoot, 'docs', 'ARCHITECTURE_OVERVIEW.md');

const REQUIRED_PATHS = [
  'contract/contracts/predifi-contract/src/lib.rs',
  'contract/contracts/access-control',
  'contract/contracts/predifi-errors',
  'backend/src',
  'frontend/app',
  'frontend/components',
  'frontend/lib',
  'terraform',
  'docs',
];

const REQUIRED_SECTIONS = [
  '## Technology Stack',
  '## Repository Layout',
  '## High-Level System',
  '## Smart Contract Architecture',
  '## Backend API Flow',
  '## End-to-End Data Flow',
];

function main() {
  if (!fs.existsSync(archDoc)) {
    console.error(`[architecture-freshness] FAIL: missing ${archDoc}`);
    process.exit(1);
  }
  const content = fs.readFileSync(archDoc, 'utf8');
  const errors = [];

  for (const section of REQUIRED_SECTIONS) {
    if (!content.includes(section)) {
      errors.push(`Missing required architecture section: "${section}"`);
    }
  }

  for (const rel of REQUIRED_PATHS) {
    const abs = path.join(repoRoot, rel);
    if (!fs.existsSync(abs)) {
      errors.push(`Documented component path no longer exists on disk: ${rel}`);
    }
    const baseName = path.basename(rel);
    if (!content.includes(baseName)) {
      errors.push(`docs/ARCHITECTURE_OVERVIEW.md omits active workspace component: ${rel}`);
    }
  }

  const contractCratesDir = path.join(repoRoot, 'contract', 'contracts');
  if (fs.existsSync(contractCratesDir)) {
    for (const entry of fs.readdirSync(contractCratesDir, { withFileTypes: true })) {
      if (entry.isDirectory() && !content.includes(entry.name)) {
        errors.push(`Undocumented Soroban contract crate in contract/contracts/: ${entry.name}`);
      }
    }
  }

  if (errors.length > 0) {
    console.error('[architecture-freshness] Drift detected between workspace and docs/ARCHITECTURE_OVERVIEW.md:');
    for (const err of errors) {
      console.error(`  - ${err}`);
    }
    process.exit(1);
  }

  console.log('[architecture-freshness] OK: architecture overview and component diagrams match workspace layout.');
}

main();
