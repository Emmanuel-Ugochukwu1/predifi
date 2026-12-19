/**
 * Tests for useClientOnly — issue #451.
 *
 * The hook must return false on the first render (server/SSR simulation)
 * and true only after the component has mounted in the browser.  This
 * prevents wallet-state branches from producing hydration mismatches.
 */

import { renderHook, act } from "@testing-library/react";
import { useClientOnly } from "@/lib/hooks/useClientOnly";

describe("useClientOnly", () => {
  it("returns false on the first render before effects run", () => {
    const { result } = renderHook(() => useClientOnly());
    // Before any useEffect fires, the value must be false so the
    // server-side and first-paint renders produce identical markup.
    expect(result.current).toBe(false);
  });

  it("returns true after the component mounts", async () => {
    const { result } = renderHook(() => useClientOnly());
    // Let useEffect run.
    await act(async () => {});
    expect(result.current).toBe(true);
  });

  it("returns true stably across re-renders after mount", async () => {
    const { result, rerender } = renderHook(() => useClientOnly());
    await act(async () => {});
    expect(result.current).toBe(true);
    rerender();
    expect(result.current).toBe(true);
  });
});
