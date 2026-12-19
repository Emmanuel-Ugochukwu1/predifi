/**
 * Tests for useOfflineMarketCache — issue #453
 *
 * Covers:
 * - Offline detection (browser online/offline events)
 * - Cache read/write round-trip via localStorage
 * - Entry bound: MAX_CACHE_ENTRIES
 * - Cache invalidation on network-id or wallet-address change
 * - isReadOnly flag when offline or API is unreachable
 */

import { renderHook, act } from "@testing-library/react";
import {
  useOfflineMarketCache,
  MAX_CACHE_ENTRIES,
} from "@/lib/hooks/useOfflineMarketCache";
import type { Pool } from "@/lib/api/pools";

function makePool(id: number): Pool {
  return {
    pool_id: id,
    name: `Pool ${id}`,
    category: "test",
    tags: [],
    total_stake: 0,
    end_time: 9999999999,
    created_at: new Date().toISOString(),
    state: "open",
    creator: "GCREATOR",
    token: "XLM",
    result: null,
  };
}

describe("useOfflineMarketCache (#453)", () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    window.localStorage.clear();
    jest.restoreAllMocks();
  });

  it("starts online when navigator.onLine is true", () => {
    Object.defineProperty(navigator, "onLine", { value: true, configurable: true });
    const { result } = renderHook(() =>
      useOfflineMarketCache("testnet", null, true),
    );
    expect(result.current.isOffline).toBe(false);
    expect(result.current.isReadOnly).toBe(false);
  });

  it("isReadOnly is true when apiReachable is false", () => {
    const { result } = renderHook(() =>
      useOfflineMarketCache("testnet", null, false),
    );
    expect(result.current.isReadOnly).toBe(true);
  });

  it("stores pools and reads them back (cache round-trip)", () => {
    const { result } = renderHook(() =>
      useOfflineMarketCache("testnet", null, true),
    );

    const pools = [makePool(1), makePool(2)];

    act(() => {
      result.current.updateCache(pools);
    });

    expect(result.current.cachedPools).toHaveLength(2);
    expect(result.current.cachedPools[0].pool.pool_id).toBe(1);
    expect(result.current.cachedPools[0].cachedAt).toBeGreaterThan(0);
  });

  it("clamps stored entries to MAX_CACHE_ENTRIES", () => {
    const { result } = renderHook(() =>
      useOfflineMarketCache("testnet", null, true),
    );

    const pools = Array.from({ length: MAX_CACHE_ENTRIES + 10 }, (_, i) =>
      makePool(i),
    );

    act(() => {
      result.current.updateCache(pools);
    });

    expect(result.current.cachedPools).toHaveLength(MAX_CACHE_ENTRIES);
  });

  it("invalidate() clears the cache", () => {
    const { result } = renderHook(() =>
      useOfflineMarketCache("testnet", null, true),
    );

    act(() => {
      result.current.updateCache([makePool(1)]);
    });
    expect(result.current.cachedPools).toHaveLength(1);

    act(() => {
      result.current.invalidate();
    });
    expect(result.current.cachedPools).toHaveLength(0);
  });

  it("invalidates and reloads when networkId changes", () => {
    const { result, rerender } = renderHook(
      ({ networkId }: { networkId: string }) =>
        useOfflineMarketCache(networkId, null, true),
      { initialProps: { networkId: "testnet" } },
    );

    act(() => {
      result.current.updateCache([makePool(1)]);
    });
    expect(result.current.cachedPools).toHaveLength(1);

    rerender({ networkId: "mainnet" });

    // Mainnet has no cached data yet.
    expect(result.current.cachedPools).toHaveLength(0);
  });

  it("invalidates when walletAddress changes", () => {
    const { result, rerender } = renderHook(
      ({ wallet }: { wallet: string | null }) =>
        useOfflineMarketCache("testnet", wallet, true),
      { initialProps: { wallet: "WALLET_A" } },
    );

    act(() => {
      result.current.updateCache([makePool(1)]);
    });

    rerender({ wallet: "WALLET_B" });
    // testnet cache was wiped on wallet change.
    expect(result.current.cachedPools).toHaveLength(0);
  });

  it("transitions to offline on 'offline' event", () => {
    Object.defineProperty(navigator, "onLine", { value: true, configurable: true });
    const { result } = renderHook(() =>
      useOfflineMarketCache("testnet", null, true),
    );
    expect(result.current.isOffline).toBe(false);

    act(() => {
      window.dispatchEvent(new Event("offline"));
    });
    expect(result.current.isOffline).toBe(true);
    expect(result.current.isReadOnly).toBe(true);
  });

  it("transitions back to online on 'online' event", () => {
    Object.defineProperty(navigator, "onLine", { value: false, configurable: true });
    const { result } = renderHook(() =>
      useOfflineMarketCache("testnet", null, true),
    );

    act(() => {
      window.dispatchEvent(new Event("online"));
    });
    expect(result.current.isOffline).toBe(false);
  });
});
