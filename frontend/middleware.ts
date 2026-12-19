import { NextRequest, NextResponse } from "next/server";
import { contentSecurityPolicy } from "./lib/securityHeaders";
import { getDirection, LOCALE_METADATA } from "./lib/rtl";

/** Locales supported by the app, used for Accept-Language negotiation. */
const SUPPORTED_LOCALE_TAGS = Object.keys(LOCALE_METADATA);

/**
 * Negotiate a locale from the Accept-Language header.
 * Returns the best supported locale, or "en" as the default.
 */
function negotiateLocale(acceptLanguage: string | null): string {
  if (!acceptLanguage) return "en";
  const tags = acceptLanguage
    .split(",")
    .map((entry) => {
      const [tag, q] = entry.trim().split(";q=");
      return { tag: (tag ?? "").trim().toLowerCase(), q: parseFloat(q ?? "1") };
    })
    .sort((a, b) => b.q - a.q);

  for (const { tag } of tags) {
    // Exact match
    if (SUPPORTED_LOCALE_TAGS.includes(tag)) return tag;
    // Language-only prefix match (e.g. "ar-SA" → "ar")
    const lang = tag.split("-")[0] ?? "";
    if (lang && SUPPORTED_LOCALE_TAGS.includes(lang)) return lang;
  }
  return "en";
}

export function middleware(request: NextRequest) {
  const nonce = Buffer.from(crypto.getRandomValues(new Uint8Array(16))).toString("base64");
  const policy = contentSecurityPolicy(nonce, {
    production: process.env.NODE_ENV === "production",
    apiUrl: process.env.NEXT_PUBLIC_API_BASE_URL,
    horizonUrl: process.env.NEXT_PUBLIC_STELLAR_HORIZON_URL,
  });
  const headers = new Headers(request.headers);
  // Overwrite untrusted incoming values. Next reads CSP to nonce its own scripts.
  headers.set("x-nonce", nonce);
  headers.set("Content-Security-Policy", policy);

  // Negotiate locale and forward it to the layout server component.
  const locale = negotiateLocale(request.headers.get("accept-language"));
  headers.set("x-locale", locale);
  headers.set("x-dir", getDirection(locale));

  const response = NextResponse.next({ request: { headers } });
  response.headers.set("Content-Security-Policy", policy);
  // HTML and RSC responses must never reuse another request's nonce via a CDN.
  response.headers.set("Cache-Control", "private, no-store");
  return response;
}

export const config = {
  // Keep image/API caching and immutable asset caching independent of HTML nonces.
  // Prefetch/RSC requests deliberately receive the policy too.
  matcher: [
    "/((?!api/|_next/static/|_next/image|favicon.ico|.*\\.(?:svg|png|jpg|jpeg|webp|ico|woff|woff2|ttf|otf|json|txt|xml)$).*)",
  ],
};
