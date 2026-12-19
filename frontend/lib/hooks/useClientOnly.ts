"use client";

/**
 * useClientOnly — returns `true` only after the component has mounted in
 * the browser.
 *
 * Issue #451 — Eliminate wallet-dependent hydration mismatches.
 *
 * Server-rendered HTML must match the initial client render; wallet state
 * (address, connection status) is never available server-side, so any
 * component that branches on it will produce a hydration mismatch unless
 * it defers that branch to a post-mount effect.
 *
 * Usage
 * ─────
 *   const isClient = useClientOnly();
 *   if (!isClient) return <Skeleton />;   // server + first paint
 *   return <WalletButton address={address} />;   // browser only
 */

import { useEffect, useState } from "react";

export function useClientOnly(): boolean {
  const [mounted, setMounted] = useState(false);
  useEffect(() => {
    setMounted(true);
  }, []);
  return mounted;
}
