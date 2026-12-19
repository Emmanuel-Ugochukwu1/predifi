"use client";

/**
 * useOfflineMarketCache — issue #453
 *
 * Offline-safe read-only cache for public market (pool) views.
 *
 * Design decisions:
 * - Caches a bounded number of public pool views in localStorage so the UI
 *   can render stale-but-readable market data when the network is unavailable.
 * - Each cache entry is stamped with a `cachedAt` timestamp so the
 *   FreshnessIndicator can show "last seen X ago" labels.
 * - Write operations (stake, claim, create) are disabled while offline;
 *   callers receive `isReadOnly: true` and must surface that to users.
 * - The cache is invalidated on network recovery or wallet-account changes
 *   so stale data never persists beyond its useful lifetime.
 * - The entry count is bounded by {@link MAX_CACHE_ENTRIES} to prevent
 *   unbounded localStorage growth.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import type { Pool } from "@/lib/api/pools";

/** Maximum number of pool entries held in the offline cache. */
export const MAX_CACHE_ENTRIES = 50;

/** localStorage key prefix. Entries are stored per-network-id. */
const CACHE_KEY_PREFIX = "predifi:market-cache:";

/** Schema version — bump when the stored shape changes. */
const CACHE_SCHEMA_VERSION = 1;

export interface CachedPoolEntry {
  pool: Pool;
  /** Unix ms when this entry was last fetched from the network. */
  cachedAt: number;
}

interface CachePayload {
  version: number;
  entries: CachedPoolEntry[];
}

function cacheKey(networkId: string): string {
  return `${CACHE_KEY_PREFIX}${networkId.toLowerCase()}`;
}

function readCache(networkId: string): CachedPoolEntry[] {
  if (typeof window === "undefined") return [];
  try {
    const raw = window.localStorage.getItem(cacheKey(networkId));
    if (!raw) return [];
    const parsed = JSON.parse(raw) as unknown;
    if (
      typeof parsed !== "object" ||
      parsed === null ||
      (parsed as CachePayload).version !== CACHE_SCHEMA_VERSION
    ) {
      return [];
    }
    const payload = parsed as CachePayload;
    if (!Array.isArray(payload.entries)) return [];
    return payload.entries.slice(0, MAX_CACHE_ENTRIES);
  } catch {
    return [];
  }
}

function writeCache(networkId: string, entries: CachedPoolEntry[]): void {
  if (typeof window === "undefined") return;
  try {
    const payload: CachePayload = {
      version: CACHE_SCHEMA_VERSION,
      entries: entries.slice(0, MAX_CACHE_ENTRIES),
    };
    window.localStorage.setItem(cacheKey(networkId), JSON.stringify(payload));
  } catch {
    // localStorage quota exceeded or unavailable — fail silently.
  }
}

function clearCache(networkId: string): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.removeItem(cacheKey(networkId));
  } catch {
    // ignore
  }
}

export interface UseOfflineMarketCacheResult {
  /** Pools currently held in the offline cache. */
  cachedPools: CachedPoolEntry[];
  /**
   * True when the browser has no network connection. Write operations
   * (stake, claim, create) must be blocked when this is true.
   */
  isOffline: boolean;
  /**
   * True when the app is operating in read-only mode (offline or the API
   * is unreachable). The UI must surface this to users so they know that
   * displayed data may be stale and that mutations are blocked.
   */
  isReadOnly: boolean;
  /**
   * Store a fresh batch of pools into the offline cache. Call this after
   * a successful API fetch so the cache is always up to date.
   */
  updateCache: (pools: Pool[]) => void;
  /**
   * Flush the cache for the current network, e.g. after a network or
   * account change that invalidates all previously cached views.
   */
  invalidate: () => void;
}

/**
 * Manage an offline-safe, read-only market cache.
 *
 * @param networkId   Identifies the Stellar/Soroban network being observed
 *                    (e.g. `"testnet"`, `"mainnet"`). Used to namespace cache
 *                    entries so data never leaks between networks.
 * @param walletAddress  Current connected wallet, or `null`. Cache is
 *                    invalidated when this value changes.
 * @param apiReachable   Pass `false` when the API layer reports an error so
 *                    the hook can enter read-only mode even on a connected
 *                    network.
 */
export function useOfflineMarketCache(
  networkId: string = "testnet",
  walletAddress: string | null = null,
  apiReachable: boolean = true,
): UseOfflineMarketCacheResult {
  const [isOffline, setIsOffline] = useState<boolean>(
    typeof navigator !== "undefined" ? !navigator.onLine : false,
  );
  const [cachedPools, setCachedPools] = useState<CachedPoolEntry[]>(() =>
    readCache(networkId),
  );

  // Track the previous wallet address to detect account changes.
  const prevWalletRef = useRef<string | null>(walletAddress);
  const prevNetworkRef = useRef<string>(networkId);

  // Invalidate when network or wallet changes.
  useEffect(() => {
    const networkChanged = prevNetworkRef.current !== networkId;
    const walletChanged = prevWalletRef.current !== walletAddress;

    if (networkChanged || walletChanged) {
      clearCache(prevNetworkRef.current);
      prevNetworkRef.current = networkId;
      prevWalletRef.current = walletAddress;
      const fresh = readCache(networkId);
      setCachedPools(fresh);
    }
  }, [networkId, walletAddress]);

  // Track browser online/offline transitions.
  useEffect(() => {
    function handleOnline() {
      setIsOffline(false);
    }
    function handleOffline() {
      setIsOffline(true);
    }

    window.addEventListener("online", handleOnline);
    window.addEventListener("offline", handleOffline);
    return () => {
      window.removeEventListener("online", handleOnline);
      window.removeEventListener("offline", handleOffline);
    };
  }, []);

  const updateCache = useCallback(
    (pools: Pool[]) => {
      const now = Date.now();
      const entries: CachedPoolEntry[] = pools
        .slice(0, MAX_CACHE_ENTRIES)
        .map((pool) => ({ pool, cachedAt: now }));
      writeCache(networkId, entries);
      setCachedPools(entries);
    },
    [networkId],
  );

  const invalidate = useCallback(() => {
    clearCache(networkId);
    setCachedPools([]);
  }, [networkId]);

  const isReadOnly = isOffline || !apiReachable;

  return { cachedPools, isOffline, isReadOnly, updateCache, invalidate };
}
