/**
 * RTL layout utilities — issue #455
 *
 * Helpers for right-to-left locale support. The `dir` attribute is applied
 * at the `<html>` element so the browser and assistive technologies both
 * respect the reading direction automatically.
 *
 * Rules:
 * - Addresses and numeric values (pool IDs, amounts, hashes) are always
 *   rendered `dir="ltr"` regardless of page direction so they read left-to-
 *   right for every user.
 * - Charts and SVG visualizations are not mirrored; only navigation, card
 *   layouts, and dialog chrome follow the page direction.
 */

/** All locales the app supports, keyed by their BCP 47 tag. */
export const LOCALE_METADATA: Record<
  string,
  { name: string; direction: "ltr" | "rtl" }
> = {
  en: { name: "English", direction: "ltr" },
  ar: { name: "العربية", direction: "rtl" },
};

/** All supported locale tags. */
export const SUPPORTED_LOCALES = Object.keys(LOCALE_METADATA) as Array<
  keyof typeof LOCALE_METADATA
>;

/** Locales whose `direction` is `"rtl"`. */
export const RTL_LOCALES = SUPPORTED_LOCALES.filter(
  (l) => LOCALE_METADATA[l].direction === "rtl",
);

/**
 * Returns the layout direction (`"ltr"` or `"rtl"`) for the given locale.
 * Falls back to `"ltr"` for unknown locales.
 */
export function getDirection(locale: string): "ltr" | "rtl" {
  return LOCALE_METADATA[locale]?.direction ?? "ltr";
}

/**
 * Returns `true` when the given locale uses a right-to-left script.
 */
export function isRTL(locale: string): boolean {
  return getDirection(locale) === "rtl";
}

/**
 * Apply `dir` to the document root so the browser flips the layout.
 *
 * Call this in a client component or layout whenever the active locale
 * changes.
 */
export function applyDocumentDirection(locale: string): void {
  if (typeof document === "undefined") return;
  document.documentElement.setAttribute("dir", getDirection(locale));
  document.documentElement.setAttribute("lang", locale);
}

/**
 * Tailwind utility helper: returns `"rtl"` or `"ltr"` class prefix tokens
 * appropriate for the given locale. Useful when building responsive RTL
 * overrides inline, e.g.:
 *
 * ```tsx
 * <div className={cn("flex gap-2", rtlClass(locale, "flex-row-reverse"))}>
 * ```
 */
export function rtlClass(
  locale: string,
  rtlClassName: string,
  ltrClassName = "",
): string {
  return isRTL(locale) ? rtlClassName : ltrClassName;
}
