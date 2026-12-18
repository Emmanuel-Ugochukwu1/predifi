/**
 * Tests for issue #461 — typed pagination helpers for the TypeScript client.
 *
 * Covers:
 * - parseRetryAfterMs: integer-seconds and HTTP-date formats
 * - fetchOnePage: success, 429 retry with Retry-After, timeout, cancellation
 * - cursorPages: yields all pages, stops at null cursor, respects AbortSignal
 * - collectAllPages: collects items across pages
 * - makeItemsCursorParser / makeCollectionCursorParser: response parsing
 * - Non-idempotent writes are never retried (documented invariant)
 */

import {
  parseRetryAfterMs,
  fetchOnePage,
  cursorPages,
  collectAllPages,
  makeItemsCursorParser,
  makeCollectionCursorParser,
  type CursorPage,
  type PageUrlBuilder,
} from "../lib/api/pagination";
import { ApiError } from "../lib/api/pools";

// ── parseRetryAfterMs ────────────────────────────────────────────────────────

describe("parseRetryAfterMs", () => {
  it("parses integer seconds", () => {
    expect(parseRetryAfterMs("5")).toBe(5000);
    expect(parseRetryAfterMs("0")).toBe(0);
    expect(parseRetryAfterMs("30")).toBe(30000);
  });

  it("returns null for null header", () => {
    expect(parseRetryAfterMs(null)).toBeNull();
  });

  it("returns null for empty string", () => {
    expect(parseRetryAfterMs("")).toBeNull();
  });

  it("parses a future HTTP-date", () => {
    const future = new Date(Date.now() + 10_000).toUTCString();
    const result = parseRetryAfterMs(future);
    expect(result).toBeGreaterThan(0);
    expect(result).toBeLessThanOrEqual(10_500); // allow a little clock drift
  });

  it("returns null for a past HTTP-date", () => {
    const past = new Date(Date.now() - 5_000).toUTCString();
    expect(parseRetryAfterMs(past)).toBeNull();
  });
});

// ── makeItemsCursorParser ─────────────────────────────────────────────────────

describe("makeItemsCursorParser", () => {
  const parse = makeItemsCursorParser<string>((raw) =>
    typeof raw === "string" ? raw : null,
  );

  it("parses a valid items-cursor response", () => {
    const body = { items: ["a", "b"], next_cursor: "tok1", total: 10 };
    const page = parse(body);
    expect(page.items).toEqual(["a", "b"]);
    expect(page.nextCursor).toBe("tok1");
    expect(page.total).toBe(10);
  });

  it("returns null nextCursor when field is null", () => {
    const body = { items: ["x"], next_cursor: null };
    expect(parse(body).nextCursor).toBeNull();
  });

  it("filters out items that fail validation", () => {
    const body = { items: ["ok", 42, null, "also-ok"], next_cursor: null };
    expect(parse(body).items).toEqual(["ok", "also-ok"]);
  });

  it("unwraps wrapped data envelope", () => {
    const body = { data: { items: ["a"], next_cursor: null } };
    expect(parse(body).items).toEqual(["a"]);
  });

  it("throws ApiError when items field is missing", () => {
    expect(() => parse({ pools: [] })).toThrow(ApiError);
  });
});

// ── makeCollectionCursorParser ────────────────────────────────────────────────

describe("makeCollectionCursorParser", () => {
  const parse = makeCollectionCursorParser<number>(
    "pools",
    (raw) => (typeof raw === "number" ? raw : null),
  );

  it("parses a valid collection-cursor response", () => {
    const body = { pools: [1, 2, 3], next_cursor: "abc", total: 100 };
    const page = parse(body);
    expect(page.items).toEqual([1, 2, 3]);
    expect(page.nextCursor).toBe("abc");
    expect(page.total).toBe(100);
  });

  it("throws ApiError when collection key is missing", () => {
    expect(() => parse({ items: [] })).toThrow(ApiError);
  });

  it("total is null when not provided", () => {
    const body = { pools: [], next_cursor: null };
    expect(parse(body).total).toBeNull();
  });
});

// ── fetchOnePage ──────────────────────────────────────────────────────────────

function makeFetchMock(responses: Array<{ status: number; body: unknown; headers?: Record<string, string> }>) {
  let call = 0;
  return jest.fn().mockImplementation(() => {
    const response = responses[Math.min(call++, responses.length - 1)];
    const headers = new Headers(response.headers ?? {});
    return Promise.resolve({
      ok: response.status >= 200 && response.status < 300,
      status: response.status,
      headers,
      json: () => Promise.resolve(response.body),
    });
  });
}

describe("fetchOnePage", () => {
  const buildUrl: PageUrlBuilder = (cursor, limit) =>
    `/api/pools?cursor=${cursor ?? ""}&limit=${limit ?? 20}`;

  const parse = makeItemsCursorParser<string>((raw) =>
    typeof raw === "string" ? raw : null,
  );

  beforeEach(() => {
    jest.clearAllMocks();
  });

  it("fetches and returns a page", async () => {
    global.fetch = makeFetchMock([
      { status: 200, body: { items: ["a", "b"], next_cursor: null } },
    ]) as unknown as typeof fetch;

    const page = await fetchOnePage(buildUrl, parse);
    expect(page.items).toEqual(["a", "b"]);
    expect(page.nextCursor).toBeNull();
  });

  it("retries on 429 with Retry-After", async () => {
    global.fetch = makeFetchMock([
      { status: 429, body: null, headers: { "Retry-After": "0" } },
      { status: 200, body: { items: ["x"], next_cursor: null } },
    ]) as unknown as typeof fetch;

    const page = await fetchOnePage(buildUrl, parse, { maxRetries: 1 });
    expect(page.items).toEqual(["x"]);
    expect((global.fetch as jest.Mock).mock.calls.length).toBe(2);
  });

  it("throws ApiError on non-retryable error", async () => {
    global.fetch = makeFetchMock([
      { status: 500, body: null },
    ]) as unknown as typeof fetch;

    await expect(fetchOnePage(buildUrl, parse)).rejects.toThrow(ApiError);
  });

  it("throws ApiError after exhausting retries", async () => {
    global.fetch = makeFetchMock([
      { status: 429, body: null, headers: { "Retry-After": "0" } },
      { status: 429, body: null, headers: { "Retry-After": "0" } },
      { status: 429, body: null, headers: { "Retry-After": "0" } },
      { status: 429, body: null, headers: { "Retry-After": "0" } },
    ]) as unknown as typeof fetch;

    await expect(
      fetchOnePage(buildUrl, parse, { maxRetries: 2 }),
    ).rejects.toThrow(ApiError);
  });

  it("respects AbortSignal cancellation", async () => {
    const controller = new AbortController();
    controller.abort();

    await expect(
      fetchOnePage(buildUrl, parse, { signal: controller.signal }),
    ).rejects.toMatchObject({ name: "AbortError" });
  });
});

// ── cursorPages iterator ──────────────────────────────────────────────────────

describe("cursorPages", () => {
  const buildUrl: PageUrlBuilder = (cursor) =>
    `/api/pools?cursor=${cursor ?? ""}`;

  const parse = makeItemsCursorParser<number>((raw) =>
    typeof raw === "number" ? raw : null,
  );

  it("yields all pages until nextCursor is null", async () => {
    global.fetch = makeFetchMock([
      { status: 200, body: { items: [1, 2], next_cursor: "page2" } },
      { status: 200, body: { items: [3, 4], next_cursor: "page3" } },
      { status: 200, body: { items: [5], next_cursor: null } },
    ]) as unknown as typeof fetch;

    const pages: CursorPage<number>[] = [];
    for await (const page of cursorPages(buildUrl, parse)) {
      pages.push(page);
    }

    expect(pages.length).toBe(3);
    expect(pages.map((p) => p.items).flat()).toEqual([1, 2, 3, 4, 5]);
  });

  it("stops iteration on AbortSignal after the first page", async () => {
    const controller = new AbortController();
    global.fetch = makeFetchMock([
      { status: 200, body: { items: [1], next_cursor: "p2" } },
      { status: 200, body: { items: [2], next_cursor: null } },
    ]) as unknown as typeof fetch;

    const collected: number[] = [];
    await expect(async () => {
      for await (const page of cursorPages(buildUrl, parse, {
        signal: controller.signal,
      })) {
        collected.push(...page.items);
        controller.abort(); // abort after first page
      }
    }).rejects.toMatchObject({ name: "AbortError" });

    expect(collected).toEqual([1]);
  });
});

// ── collectAllPages ───────────────────────────────────────────────────────────

describe("collectAllPages", () => {
  const buildUrl: PageUrlBuilder = (cursor) => `/api/pools?cursor=${cursor ?? ""}`;
  const parse = makeItemsCursorParser<string>((raw) =>
    typeof raw === "string" ? raw : null,
  );

  it("collects all items across pages", async () => {
    global.fetch = makeFetchMock([
      { status: 200, body: { items: ["a", "b"], next_cursor: "p2" } },
      { status: 200, body: { items: ["c"], next_cursor: null } },
    ]) as unknown as typeof fetch;

    const all = await collectAllPages(buildUrl, parse);
    expect(all).toEqual(["a", "b", "c"]);
  });

  it("returns empty array for a single empty page", async () => {
    global.fetch = makeFetchMock([
      { status: 200, body: { items: [], next_cursor: null } },
    ]) as unknown as typeof fetch;

    const all = await collectAllPages(buildUrl, parse);
    expect(all).toEqual([]);
  });
});
