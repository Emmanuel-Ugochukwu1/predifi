/**
 * Tests for issue #459 — Harden rendering of external market metadata.
 *
 * Covers:
 * - Safe-link rejects unsafe URL schemes (javascript:, data:, credentials)
 * - Safe-link accepts and normalizes valid HTTPS URLs
 * - Provenance labels are applied and surfaced
 * - ExternalMetadataCard sanitizes title/description and validates the link
 * - Navigation interference: unsafe href results in aria-disabled
 */

import React from "react";
import { render, screen } from "@testing-library/react";
import "@testing-library/jest-dom";

import {
  normalizeExternalUrl,
  sanitizeRichText,
  SafeExternalLink,
  ExternalMetadataCard,
  PROVENANCE_LABELS,
  type ContentProvenance,
} from "../lib/security";

// ── normalizeExternalUrl ──────────────────────────────────────────────────────

describe("normalizeExternalUrl — unsafe schemes rejected", () => {
  it.each([
    "javascript:alert(1)",
    "java\u0000script:alert(1)",
    "data:text/html,<script>alert(1)</script>",
    "vbscript:msgbox(1)",
    "https://user:pass@example.com/",
    "  javascript:void(0)  ",
    "\u200Bjavascript:alert(1)",
  ])("rejects %s", (url) => {
    expect(normalizeExternalUrl(url)).toBeNull();
  });
});

describe("normalizeExternalUrl — safe URLs accepted", () => {
  it("normalizes HTTPS URL", () => {
    expect(normalizeExternalUrl("https://example.com/market/1")).toBe(
      "https://example.com/market/1",
    );
  });

  it("normalizes HTTP URL", () => {
    expect(normalizeExternalUrl("http://example.com/")).toBe("http://example.com/");
  });

  it("strips leading/trailing whitespace", () => {
    expect(normalizeExternalUrl("  HTTPS://Example.COM/path  ")).toBe(
      "https://example.com/path",
    );
  });

  it("URL-encodes spaces in path", () => {
    expect(normalizeExternalUrl("https://example.com/a path")).toBe(
      "https://example.com/a%20path",
    );
  });

  it("returns null for non-string input", () => {
    expect(normalizeExternalUrl(null)).toBeNull();
    expect(normalizeExternalUrl(42)).toBeNull();
    expect(normalizeExternalUrl(undefined)).toBeNull();
  });
});

// ── PROVENANCE_LABELS completeness ────────────────────────────────────────────

describe("PROVENANCE_LABELS", () => {
  const tiers: ContentProvenance[] = ["operator", "creator", "external-feed", "unknown"];

  it.each(tiers)("has a non-empty label for %s", (tier) => {
    expect(typeof PROVENANCE_LABELS[tier]).toBe("string");
    expect(PROVENANCE_LABELS[tier].length).toBeGreaterThan(0);
  });
});

// ── SafeExternalLink ──────────────────────────────────────────────────────────

describe("SafeExternalLink", () => {
  it("renders a valid link with correct attributes", () => {
    render(
      <SafeExternalLink href="https://example.com/market" provenance="operator">
        View source
      </SafeExternalLink>,
    );
    const link = screen.getByRole("link", { name: /view source/i });
    expect(link).toHaveAttribute("href", "https://example.com/market");
    expect(link).toHaveAttribute("target", "_blank");
    expect(link).toHaveAttribute("rel", "noopener noreferrer");
    expect(link).toHaveAttribute("data-provenance", "operator");
  });

  it("renders aria-disabled and no href for unsafe URL", () => {
    render(
      <SafeExternalLink href="javascript:alert(1)">Unsafe</SafeExternalLink>,
    );
    // When href is rejected, the anchor has no href and aria-disabled="true".
    // Use a text query since the element has no href (not a full link role).
    const link = screen.getByText("Unsafe").closest("a");
    expect(link).not.toBeNull();
    expect(link).not.toHaveAttribute("href");
    expect(link).toHaveAttribute("aria-disabled", "true");
  });

  it("defaults provenance to unknown", () => {
    render(<SafeExternalLink href="https://example.com">Link</SafeExternalLink>);
    expect(screen.getByRole("link")).toHaveAttribute("data-provenance", "unknown");
  });

  it("preserves additional rel tokens", () => {
    render(
      <SafeExternalLink href="https://example.com" rel="sponsored">
        Ad
      </SafeExternalLink>,
    );
    expect(screen.getByRole("link")).toHaveAttribute(
      "rel",
      "sponsored noopener noreferrer",
    );
  });
});

// ── ExternalMetadataCard ──────────────────────────────────────────────────────

describe("ExternalMetadataCard", () => {
  it("renders sanitized title and description", () => {
    render(
      <ExternalMetadataCard
        title="<b>Market</b><script>alert(1)</script> title"
        description="Description with <img src=x onerror=alert(1)> tag"
        provenance="creator"
      />,
    );
    expect(screen.getByTestId("metadata-title").textContent).toContain("Market");
    expect(screen.getByTestId("metadata-title").textContent).not.toContain("<");
    expect(screen.getByTestId("metadata-description").textContent).not.toContain("<");
  });

  it("shows provenance label", () => {
    render(<ExternalMetadataCard provenance="external-feed" />);
    expect(screen.getByTestId("provenance-label")).toHaveTextContent(
      PROVENANCE_LABELS["external-feed"],
    );
  });

  it("renders source link for valid URL", () => {
    render(
      <ExternalMetadataCard
        sourceUrl="https://data.example.com/feed/1"
        provenance="external-feed"
      />,
    );
    const link = screen.getByRole("link", { name: /source/i });
    expect(link).toHaveAttribute("href", "https://data.example.com/feed/1");
    expect(link).toHaveAttribute("rel", "noopener noreferrer");
  });

  it("omits source link for unsafe URL — prevents navigation interference", () => {
    render(
      <ExternalMetadataCard
        sourceUrl="javascript:alert(1)"
        provenance="unknown"
      />,
    );
    expect(screen.queryByRole("link")).toBeNull();
  });

  it("renders nothing for empty title and description", () => {
    render(<ExternalMetadataCard provenance="operator" />);
    expect(screen.queryByTestId("metadata-title")).toBeNull();
    expect(screen.queryByTestId("metadata-description")).toBeNull();
  });

  it("strips Unicode direction-override characters from title", () => {
    render(
      <ExternalMetadataCard
        title={"pay\u202Eload now"}
        provenance="creator"
      />,
    );
    // \u202E (RIGHT-TO-LEFT OVERRIDE) must be stripped
    expect(screen.getByTestId("metadata-title").textContent).not.toContain(
      "\u202E",
    );
  });
});

// ── sanitizeRichText edge cases ───────────────────────────────────────────────

describe("sanitizeRichText", () => {
  it("strips script blocks", () => {
    expect(sanitizeRichText("<script>alert(1)</script>text")).toBe("text");
  });

  it("strips all HTML tags", () => {
    expect(sanitizeRichText("<b>bold</b> and <i>italic</i>")).toBe(
      "bold and italic",
    );
  });

  it("removes control characters", () => {
    expect(sanitizeRichText("a\u0000b\u001Fc")).toBe("a b c");
  });

  it("caps at maxLength including ellipsis", () => {
    const result = sanitizeRichText("abcdefgh", 5);
    expect(result.length).toBe(5);
    expect(result.endsWith("…")).toBe(true);
  });

  it("returns empty string for non-string input", () => {
    expect(sanitizeRichText(null)).toBe("");
    expect(sanitizeRichText(42)).toBe("");
    expect(sanitizeRichText(undefined)).toBe("");
  });
});
