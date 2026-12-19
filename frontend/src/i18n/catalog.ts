/**
 * Localization catalog for PrediFi.
 *
 * Rules:
 * - Display-only: locale and asset metadata are used only for display formatting.
 * - Base units (bigint amounts, contract IDs, pool IDs) are NEVER localized;
 *   they pass through to the UI unchanged.
 * - DST-safe: all date/time formatting uses explicit IANA timezone identifiers,
 *   never offsets. Missing timezone metadata falls back to UTC.
 * - Missing-metadata fallback: when locale metadata is absent or malformed the
 *   formatter returns the raw value unmodified rather than throwing.
 */

/** Supported locale tags (IETF BCP 47). */
export const SUPPORTED_LOCALES: readonly string[] = [
  "en",
  "de",
  "fi",
  "hu",
  "ar",
  "he",
];

/**
 * Catalog message keys that every locale must define.
 * Keys use dot notation for readability; validation and `toHaveProperty` both
 * treat them as nested-object paths.
 */
export const REQUIRED_KEYS: readonly string[] = [
  "pool.status.active",
  "pool.status.closed",
  "pool.status.resolved",
  "pool.status.cancelled",
  "transaction.type.deposit",
  "transaction.type.withdrawal",
  "transaction.type.claim",
  "transaction.count",
];

/**
 * Source (English) message catalog as a nested object.
 *
 * Keys are navigable via `toHaveProperty("pool.status.active")` in Jest.
 * The flat dotted-key representation used by IntlProvider is derived at
 * runtime by `getMessagesForLocale`, which calls `flattenMessages`.
 */
export const messages = {
  pool: {
    status: {
      active: "Active",
      closed: "Closed",
      resolved: "Resolved",
      cancelled: "Cancelled",
    },
  },
  transaction: {
    type: {
      deposit: "Deposit",
      withdrawal: "Withdrawal",
      claim: "Claim",
    },
    count: "{count, plural, one {# transaction} other {# transactions}}",
  },
} as const;

/** Per-locale message overrides in flat dotted-key form for easy merging. */
const LOCALE_FLAT_OVERRIDES: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  de: {
    "pool.status.active": "Aktiv",
    "pool.status.closed": "Geschlossen",
    "pool.status.resolved": "Abgeschlossen",
    "pool.status.cancelled": "Abgebrochen",
    "transaction.type.deposit": "Einzahlung",
    "transaction.type.withdrawal": "Auszahlung",
    "transaction.type.claim": "Einlösen",
    "transaction.count": "{count, plural, one {# Transaktion} other {# Transaktionen}}",
  },
  fi: {
    "pool.status.active": "Aktiivinen",
    "pool.status.closed": "Suljettu",
    "pool.status.resolved": "Ratkaistu",
    "pool.status.cancelled": "Peruutettu",
    "transaction.type.deposit": "Talletus",
    "transaction.type.withdrawal": "Nosto",
    "transaction.type.claim": "Lunastus",
    "transaction.count": "{count, plural, one {# tapahtuma} other {# tapahtumaa}}",
  },
  hu: {
    "pool.status.active": "Aktív",
    "pool.status.closed": "Lezárt",
    "pool.status.resolved": "Megoldott",
    "pool.status.cancelled": "Törölt",
    "transaction.type.deposit": "Befizetés",
    "transaction.type.withdrawal": "Kifizetés",
    "transaction.type.claim": "Igénylés",
    "transaction.count": "{count, plural, one {# tranzakció} other {# tranzakció}}",
  },
  ar: {
    "pool.status.active": "نشط",
    "pool.status.closed": "مغلق",
    "pool.status.resolved": "محلول",
    "pool.status.cancelled": "ملغى",
    "transaction.type.deposit": "إيداع",
    "transaction.type.withdrawal": "سحب",
    "transaction.type.claim": "مطالبة",
    "transaction.count": "{count, plural, one {# معاملة} other {# معاملات}}",
  },
  he: {
    "pool.status.active": "פעיל",
    "pool.status.closed": "סגור",
    "pool.status.resolved": "פוּתַּר",
    "pool.status.cancelled": "בוטל",
    "transaction.type.deposit": "הפקדה",
    "transaction.type.withdrawal": "משיכה",
    "transaction.type.claim": "תביעה",
    "transaction.count": "{count, plural, one {# עסקה} other {# עסקאות}}",
  },
};

/** Recursively flatten a nested object into dotted-key form for IntlProvider. */
function flattenMessages(
  obj: Record<string, unknown>,
  prefix = "",
): Record<string, string> {
  const result: Record<string, string> = {};
  for (const [key, value] of Object.entries(obj)) {
    const fullKey = prefix ? `${prefix}.${key}` : key;
    if (typeof value === "string") {
      result[fullKey] = value;
    } else if (value && typeof value === "object" && !Array.isArray(value)) {
      Object.assign(result, flattenMessages(value as Record<string, unknown>, fullKey));
    }
  }
  return result;
}

/** English messages in flat dotted-key form for use as IntlProvider messages. */
const EN_FLAT = flattenMessages(messages as unknown as Record<string, unknown>);

/** Merge locale-specific flat-key overrides on top of the English flat catalog. */
export function getMessagesForLocale(locale: string): Record<string, string> {
  const overrides = LOCALE_FLAT_OVERRIDES[locale.split("-")[0]] ?? {};
  return { ...EN_FLAT, ...overrides };
}

// ── Catalog validation ────────────────────────────────────────────────────────

/** Valid plural category tokens per ICU MessageFormat. */
const VALID_PLURAL_CATEGORIES = new Set([
  "zero",
  "one",
  "two",
  "few",
  "many",
  "other",
]);

/**
 * Minimal ICU plural syntax check: extracts category tokens from a plural
 * message and rejects any that are not in the valid set.
 *
 * We scan for the top-level `{..., plural, ...}` block by counting brace depth
 * rather than relying on a simple regex, so nested message fragments don't
 * confuse the parser.
 */
function validatePluralMessage(value: string): boolean {
  const pluralHeaderMatch = /\{[^,{]+,\s*(?:plural|selectordinal)\s*,/.exec(value);
  if (!pluralHeaderMatch) return true; // not a plural message, skip

  const start = pluralHeaderMatch.index;
  let depth = 0;
  let end = -1;
  for (let i = start; i < value.length; i++) {
    if (value[i] === "{") depth++;
    else if (value[i] === "}") {
      depth--;
      if (depth === 0) { end = i; break; }
    }
  }

  if (end === -1) return true; // unbalanced — skip

  const full = value.slice(start + 1, end);

  // Skip the selector and type prefix to get to the category body.
  const headerMatch = /^[^,]+,\s*(?:plural|selectordinal)\s*,\s*/.exec(full);
  const bodyContent = headerMatch ? full.slice(headerMatch[0].length) : full;

  // Extract category tokens: identifiers that immediately precede a `{` at depth 0.
  let bodyDepth = 0;
  let tokenStart = -1;
  const categories: string[] = [];

  for (let i = 0; i < bodyContent.length; i++) {
    const ch = bodyContent[i];
    if (ch === "{") {
      if (bodyDepth === 0 && tokenStart !== -1) {
        const token = bodyContent.slice(tokenStart, i).trim();
        if (token) categories.push(token);
        tokenStart = -1;
      }
      bodyDepth++;
    } else if (ch === "}") {
      bodyDepth--;
      if (bodyDepth === 0) tokenStart = i + 1;
    } else if (bodyDepth === 0) {
      if (/\S/.test(ch) && tokenStart === -1) tokenStart = i;
    }
  }

  for (const category of categories) {
    if (/^=\d+$/.test(category)) continue; // exact-match forms are valid
    if (!VALID_PLURAL_CATEGORIES.has(category)) return false;
  }
  return true;
}

export interface CatalogValidationResult {
  valid: boolean;
  missingKeys: string[];
  invalidPlurals: string[];
}

/** Options for catalog validation (used in tests to inject faults). */
export interface ValidateCatalogOptions {
  /** Keys to omit from the validated catalog (simulates missing keys). */
  omit?: string[];
  /** Flat dotted-key overrides to inject into the validated catalog. */
  override?: Record<string, string>;
}

/**
 * Validate a locale's flat catalog:
 * - Every REQUIRED_KEY must be present (omitted keys are treated as missing).
 * - Every plural message must use only valid ICU category tokens.
 */
export function validateCatalog(
  locale: string,
  options: ValidateCatalogOptions = {},
): CatalogValidationResult {
  const catalog = getMessagesForLocale(locale);

  if (options.override) {
    for (const [k, v] of Object.entries(options.override)) {
      catalog[k] = v;
    }
  }

  const omitSet = new Set(options.omit ?? []);

  const missingKeys: string[] = [];
  for (const key of REQUIRED_KEYS) {
    if (omitSet.has(key) || !(key in catalog)) {
      missingKeys.push(key);
    }
  }

  const invalidPlurals: string[] = [];
  for (const [key, value] of Object.entries(catalog)) {
    if (omitSet.has(key)) continue;
    if (!validatePluralMessage(value)) {
      invalidPlurals.push(key);
    }
  }

  return {
    valid: missingKeys.length === 0 && invalidPlurals.length === 0,
    missingKeys,
    invalidPlurals,
  };
}
