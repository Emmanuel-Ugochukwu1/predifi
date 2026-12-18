import type { AnchorHTMLAttributes, ReactNode } from "react";

/**
 * Provenance labels for external content.
 *
 * Every piece of external market metadata rendered in the UI must carry one of
 * these labels so users know where the content originated and can judge its
 * trustworthiness.
 */
export type ContentProvenance =
  | "operator"       // Configured by the market operator — highest trust
  | "creator"        // Submitted by the market creator — user-generated
  | "external-feed"  // Fetched from an external data source — lower trust
  | "unknown";       // Source cannot be determined — lowest trust

/** Human-readable labels surfaced in the UI for each provenance tier. */
export const PROVENANCE_LABELS: Record<ContentProvenance, string> = {
  operator: "Provided by operator",
  creator: "Provided by creator",
  "external-feed": "From external feed",
  unknown: "Source unknown",
};

/** Treat untrusted content as plain text; the supported rich-text allowlist is empty. */
export function sanitizeRichText(input: unknown, maxLength = 10_000): string {
  if (typeof input !== "string") return "";
  const withoutDangerousBlocks = input.replace(
    /<(script|style|iframe|object|embed|svg|math)\b[^>]*>[\s\S]*?<\/\1\s*>/gi,
    " ",
  );
  const plainText = withoutDangerousBlocks
    .replace(/<[^>]*>/g, " ")
    .normalize("NFKC")
    .replace(
      /[\u0000-\u001F\u007F-\u009F\u2028\u2029\u200B-\u200F\u202A-\u202E\u2060\u2066-\u2069\uFEFF]/g,
      " ",
    )
    .replace(/\s+/g, " ")
    .trim();
  return plainText.length <= maxLength
    ? plainText
    : `${plainText.slice(0, Math.max(0, maxLength - 1)).trimEnd()}…`;
}

/** Return a normalized web URL, or null for non-web/scriptable destinations. */
export function normalizeExternalUrl(input: unknown): string | null {
  if (typeof input !== "string") return null;
  const candidate = input
    .normalize("NFKC")
    .replace(/[\u0000-\u001F\u007F-\u009F\u200B-\u200F\u202A-\u202E\u2060\u2066-\u2069\uFEFF]/g, "")
    .trim();
  try {
    const url = new URL(candidate);
    if (!["http:", "https:"].includes(url.protocol) || url.username || url.password) return null;
    return url.toString();
  } catch {
    return null;
  }
}

type SafeExternalLinkProps = Omit<AnchorHTMLAttributes<HTMLAnchorElement>, "href" | "children"> & {
  href: string | null | undefined;
  children: ReactNode;
  /**
   * Provenance of the link destination. Rendered as an accessible label and
   * used as a signal for future link-policy enforcement. Defaults to "unknown".
   */
  provenance?: ContentProvenance;
};

export function SafeExternalLink({
  href,
  children,
  rel,
  provenance = "unknown",
  ...props
}: SafeExternalLinkProps) {
  const safeHref = normalizeExternalUrl(href);
  const provenanceLabel = PROVENANCE_LABELS[provenance];
  return (
    <a
      {...props}
      href={safeHref ?? undefined}
      target="_blank"
      rel={rel ? `${rel} noopener noreferrer` : "noopener noreferrer"}
      aria-disabled={safeHref ? props["aria-disabled"] : "true"}
      data-provenance={provenance}
      title={props.title ?? provenanceLabel}
    >
      {children}
    </a>
  );
}

/** Props for a card that renders untrusted external market metadata safely. */
export interface ExternalMetadataCardProps {
  /** Raw title string from the external source. Will be sanitized. */
  title?: unknown;
  /** Raw description string from the external source. Will be sanitized. */
  description?: unknown;
  /** Raw URL string for the metadata source link. Will be normalized. */
  sourceUrl?: unknown;
  /** Provenance tier of the metadata. Rendered as a visible label. */
  provenance?: ContentProvenance;
}

/**
 * Render external market metadata safely.
 *
 * - Title and description are sanitized with `sanitizeRichText`.
 * - The source link is validated with `normalizeExternalUrl`; unsafe schemes
 *   (javascript:, data:, etc.) result in no link being rendered.
 * - A provenance label is always shown so users know the metadata origin.
 * - Navigation from this card never interferes with the signing flow: the link
 *   opens in a new tab with `noopener noreferrer` and the component contains
 *   no form submission or history-modifying side effects.
 */
export function ExternalMetadataCard({
  title,
  description,
  sourceUrl,
  provenance = "unknown",
}: ExternalMetadataCardProps) {
  const safeTitle = sanitizeRichText(title, 120);
  const safeDescription = sanitizeRichText(description, 500);
  const safeUrl = normalizeExternalUrl(sourceUrl);
  const provenanceLabel = PROVENANCE_LABELS[provenance];

  return (
    <div data-provenance={provenance}>
      {safeTitle && <p data-testid="metadata-title">{safeTitle}</p>}
      {safeDescription && <p data-testid="metadata-description">{safeDescription}</p>}
      <span data-testid="provenance-label" aria-label={`Content provenance: ${provenanceLabel}`}>
        {provenanceLabel}
      </span>
      {safeUrl && (
        <SafeExternalLink href={safeUrl} provenance={provenance}>
          Source
        </SafeExternalLink>
      )}
    </div>
  );
}
