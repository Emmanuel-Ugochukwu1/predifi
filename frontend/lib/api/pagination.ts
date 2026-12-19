/**
 * Typed pagination helpers for the PrediFi TypeScript client (#461).
 *
 * Supports:
 * - Cursor-based iteration via `CursorPage<T>` and `cursorPages()`
 * - AbortSignal cancellation
 * - Per-request timeouts
 * - Server-directed retries (Retry-After header) with bounded back-off
 * - Non-idempotent writes are NEVER automatically retried
 */

import { ApiError, TimeoutError } from "./pools";

// ── Types ─────────────────────────────────────────────────────────────────────

/**
 * A single page of cursor-paginated results.
 *
 * `nextCursor` is `null` when the final page has been reached. Pass it as
 * `cursor` to the next fetch to advance the iteration.
 */
export interface CursorPage<T> {
  items: T[];
  /** Opaque cursor to pass on the next request, or null when exhausted. */
  nextCursor: string | null;
  /** Total number of items available across all pages, when the server reports it. */
  total: number | null;
}

/**
 * Options for a single cursor page fetch.
 */
export interface FetchPageOptions {
  /** Opaque cursor from the previous page. Omit to start from the beginning. */
  cursor?: string | null;
  /** Maximum items per page. The server may return fewer. */
  limit?: number;
  /** Timeout in milliseconds for this request. */
  timeoutMs?: number;
  /** AbortSignal to cancel the request. */
  signal?: AbortSignal;
}

/**
 * Options for the `cursorPages()` async iterator.
 */
export interface CursorPagesOptions {
  /** Starting cursor. Omit to start from the first page. */
  initialCursor?: string | null;
  /** Items per page requested from the server. */
  limit?: number;
  /** Timeout in milliseconds applied to each individual page request. */
  timeoutMs?: number;
  /** AbortSignal to stop iteration at any page boundary. */
  signal?: AbortSignal;
  /**
   * Maximum number of server-directed retries per page. Applies only to
   * `429 Too Many Requests` responses. Defaults to 3.
   * Non-idempotent writes are never retried automatically — this iterator
   * is for read-only pagination only.
   */
  maxRetries?: number;
  /**
   * Maximum back-off delay in milliseconds when the server sends a
   * `Retry-After` header. Defaults to 30 000 ms (30 s).
   */
  maxRetryDelayMs?: number;
}

/**
 * A fetcher function that retrieves one page given a URL.
 * Must return a `CursorPage<T>`.
 */
export type PageFetcher<T> = (
  url: string,
  options?: { signal?: AbortSignal },
) => Promise<CursorPage<T>>;

/**
 * A URL builder that accepts an optional cursor and limit, returning the URL
 * for the corresponding page.
 */
export type PageUrlBuilder = (cursor: string | null, limit?: number) => string;

// ── Helpers ───────────────────────────────────────────────────────────────────

/**
 * Parse the `Retry-After` response header into milliseconds.
 * Accepts both integer-seconds and HTTP-date formats.
 * Returns `null` when the header is absent or unparseable.
 */
export function parseRetryAfterMs(header: string | null): number | null {
  if (!header) return null;
  const seconds = Number(header.trim());
  if (Number.isFinite(seconds) && seconds >= 0) return Math.round(seconds * 1000);
  const date = new Date(header);
  const delta = date.getTime() - Date.now();
  return Number.isFinite(delta) && delta >= 0 ? delta : null;
}

/**
 * Sleep for `ms` milliseconds, respecting an optional AbortSignal.
 * Rejects with an `AbortError` if the signal fires during the wait.
 */
function sleep(ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise<void>((resolve, reject) => {
    if (signal?.aborted) {
      reject(new DOMException("Aborted", "AbortError"));
      return;
    }
    const id = setTimeout(() => {
      signal?.removeEventListener("abort", onAbort);
      resolve();
    }, ms);
    function onAbort() {
      clearTimeout(id);
      reject(new DOMException("Aborted", "AbortError"));
    }
    signal?.addEventListener("abort", onAbort, { once: true });
  });
}

/**
 * Wrap a fetch with a per-call timeout, merging it with any caller-supplied
 * AbortSignal so cancellation from either source works.
 */
async function fetchWithBudget(
  url: string,
  options: { signal?: AbortSignal; timeoutMs?: number },
): Promise<Response> {
  const { signal, timeoutMs } = options;

  if (!timeoutMs) {
    if (signal?.aborted) throw new DOMException("Aborted", "AbortError");
    const res = await fetch(url, { signal });
    return res;
  }

  const timeoutController = new AbortController();
  const timeoutId = setTimeout(
    () => timeoutController.abort(),
    timeoutMs,
  );

  // If the caller also supplied a signal, forward its abort into our controller
  function forwardAbort() {
    timeoutController.abort();
  }
  signal?.addEventListener("abort", forwardAbort, { once: true });

  try {
    const res = await fetch(url, { signal: timeoutController.signal });
    return res;
  } catch (err) {
    if (err instanceof Error && err.name === "AbortError") {
      if (signal?.aborted) throw err; // caller-initiated cancellation — propagate as-is
      throw new TimeoutError(`Request timeout after ${timeoutMs}ms`);
    }
    throw err;
  } finally {
    clearTimeout(timeoutId);
    signal?.removeEventListener("abort", forwardAbort);
  }
}

// ── Core fetch-one-page primitive ─────────────────────────────────────────────

/**
 * Fetch a single cursor page, honouring the `Retry-After` header on 429.
 *
 * @param buildUrl - Builds the full URL for a given cursor + limit.
 * @param parse - Parses the JSON response body into a `CursorPage<T>`.
 * @param options - Per-call options (cursor, limit, timeout, signal, retries).
 */
export async function fetchOnePage<T>(
  buildUrl: PageUrlBuilder,
  parse: (body: unknown) => CursorPage<T>,
  options: FetchPageOptions & {
    maxRetries?: number;
    maxRetryDelayMs?: number;
  } = {},
): Promise<CursorPage<T>> {
  const {
    cursor = null,
    limit,
    timeoutMs,
    signal,
    maxRetries = 3,
    maxRetryDelayMs = 30_000,
  } = options;

  const url = buildUrl(cursor, limit);
  let attempt = 0;

  while (true) {
    if (signal?.aborted) throw new DOMException("Aborted", "AbortError");

    let res: Response;
    try {
      res = await fetchWithBudget(url, { signal, timeoutMs });
    } catch (err) {
      throw err;
    }

    if (res.status === 429 && attempt < maxRetries) {
      const retryAfterMs = parseRetryAfterMs(res.headers.get("Retry-After"));
      const delayMs = Math.min(retryAfterMs ?? 1_000 * 2 ** attempt, maxRetryDelayMs);
      attempt++;
      await sleep(delayMs, signal);
      continue;
    }

    if (!res.ok) {
      throw new ApiError(`Pagination request failed (HTTP ${res.status})`, res.status);
    }

    const body = await res.json();
    return parse(body);
  }
}

// ── Async iterator ────────────────────────────────────────────────────────────

/**
 * Async iterator that yields every page of a cursor-paginated endpoint.
 *
 * ```ts
 * for await (const page of cursorPages(buildUrl, parse, { limit: 50, signal })) {
 *   process(page.items);
 * }
 * ```
 *
 * Iteration stops when:
 * - `nextCursor` is `null` (last page reached), or
 * - the supplied `AbortSignal` fires (throws `AbortError`).
 *
 * Server-directed retries (HTTP 429 + `Retry-After`) are handled
 * transparently per page, up to `maxRetries`.
 *
 * Non-idempotent writes are NEVER retried by this helper.
 */
export async function* cursorPages<T>(
  buildUrl: PageUrlBuilder,
  parse: (body: unknown) => CursorPage<T>,
  options: CursorPagesOptions = {},
): AsyncGenerator<CursorPage<T>> {
  const {
    initialCursor = null,
    limit,
    timeoutMs,
    signal,
    maxRetries = 3,
    maxRetryDelayMs = 30_000,
  } = options;

  let cursor: string | null = initialCursor;

  do {
    if (signal?.aborted) throw new DOMException("Aborted", "AbortError");

    const page = await fetchOnePage(buildUrl, parse, {
      cursor,
      limit,
      timeoutMs,
      signal,
      maxRetries,
      maxRetryDelayMs,
    });

    yield page;
    cursor = page.nextCursor;
  } while (cursor !== null);
}

// ── Convenience: collect all pages ───────────────────────────────────────────

/**
 * Collect all items across every page into one array.
 *
 * Use only when the total result set is known to be small. For large sets,
 * prefer the `cursorPages()` iterator so memory is bounded per page.
 *
 * Respects cancellation and timeout identically to `cursorPages()`.
 */
export async function collectAllPages<T>(
  buildUrl: PageUrlBuilder,
  parse: (body: unknown) => CursorPage<T>,
  options: CursorPagesOptions = {},
): Promise<T[]> {
  const all: T[] = [];
  for await (const page of cursorPages(buildUrl, parse, options)) {
    all.push(...page.items);
  }
  return all;
}

// ── Convenience: parse helpers for common response shapes ────────────────────

/**
 * Build a `parse` function for responses of the shape:
 * `{ items: T[], next_cursor: string | null, total?: number }`.
 */
export function makeItemsCursorParser<T>(
  validateItem: (raw: unknown) => T | null,
): (body: unknown) => CursorPage<T> {
  return (body: unknown): CursorPage<T> => {
    if (!body || typeof body !== "object") {
      throw new ApiError("Invalid paginated response shape", 500);
    }
    const obj = body as Record<string, unknown>;
    const payload =
      obj.data && typeof obj.data === "object"
        ? (obj.data as Record<string, unknown>)
        : obj;

    if (!Array.isArray(payload.items)) {
      throw new ApiError("Invalid paginated response: missing items array", 500);
    }

    const items = (payload.items as unknown[])
      .map(validateItem)
      .filter((item): item is T => item !== null);

    const nextCursor =
      typeof payload.next_cursor === "string" ? payload.next_cursor : null;

    const total =
      typeof payload.total === "number" && Number.isFinite(payload.total)
        ? payload.total
        : null;

    return { items, nextCursor, total };
  };
}

/**
 * Build a `parse` function for responses of the shape:
 * `{ <collectionKey>: T[], next_cursor: string | null, total?: number }`.
 *
 * Example: `{ pools: [...], next_cursor: "abc", total: 42 }`.
 */
export function makeCollectionCursorParser<T>(
  collectionKey: string,
  validateItem: (raw: unknown) => T | null,
): (body: unknown) => CursorPage<T> {
  return (body: unknown): CursorPage<T> => {
    if (!body || typeof body !== "object") {
      throw new ApiError("Invalid paginated response shape", 500);
    }
    const obj = body as Record<string, unknown>;
    const payload =
      obj.data && typeof obj.data === "object"
        ? (obj.data as Record<string, unknown>)
        : obj;

    if (!Array.isArray(payload[collectionKey])) {
      throw new ApiError(
        `Invalid paginated response: missing '${collectionKey}' array`,
        500,
      );
    }

    const items = (payload[collectionKey] as unknown[])
      .map(validateItem)
      .filter((item): item is T => item !== null);

    const nextCursor =
      typeof payload.next_cursor === "string" ? payload.next_cursor : null;

    const total =
      typeof payload.total === "number" && Number.isFinite(payload.total)
        ? payload.total
        : null;

    return { items, nextCursor, total };
  };
}
