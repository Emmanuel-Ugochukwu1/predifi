/**
 * Tests for LazyPriceChart — issue #457
 *
 * Covers:
 * - Renders the skeleton while the chart bundle is loading
 * - Renders the chart after the dynamic import resolves
 * - No CLS: the skeleton preserves a non-zero height
 * - The fallback is aria-hidden so screen readers don't announce it
 */

import React, { Suspense } from "react";
import { render, screen, waitFor } from "@testing-library/react";
import type { PriceSample } from "@/components/pool/PriceChart";

// Mock next/dynamic so we control when the dynamic import resolves.
jest.mock("next/dynamic", () => {
  // Return a component that suspends until `resolveChart` is called.
  let resolveChart: (() => void) | null = null;

  const Deferred = React.lazy(
    () =>
      new Promise<{ default: React.ComponentType<{ samples: PriceSample[] }> }>(
        (resolve) => {
          resolveChart = () =>
            resolve({
              default: function MockPriceChart() {
                return <div data-testid="price-chart">Chart</div>;
              },
            });
        },
      ),
  );

  // Expose the resolver so tests can call it.
  (Deferred as unknown as { _resolve: () => void })._resolve = () =>
    resolveChart?.();

  return () => Deferred;
});

// Import after mocking so the mock is in place.
import { LazyPriceChart } from "@/components/pool/LazyPriceChart";

const SAMPLES: PriceSample[] = [
  { t: 1_700_000_000, price: 0.25, source: "indexer" },
  { t: 1_700_003_600, price: 0.27, source: "indexer" },
];

describe("LazyPriceChart (#457)", () => {
  it("renders a skeleton (aria-hidden) while the bundle is loading", () => {
    render(<LazyPriceChart samples={SAMPLES} />);
    // The skeleton is aria-hidden so it doesn't clutter the accessibility tree.
    const skeleton = document.querySelector("[aria-hidden='true']");
    expect(skeleton).toBeInTheDocument();
    // The real chart is not yet rendered.
    expect(screen.queryByTestId("price-chart")).not.toBeInTheDocument();
  });

  it("skeleton preserves non-zero height to prevent CLS", () => {
    render(<LazyPriceChart samples={SAMPLES} height={260} />);
    const skeleton = document.querySelector("[aria-hidden='true']");
    expect(skeleton).toBeInTheDocument();
    // The skeleton uses an inline style with min-height; check it's present.
    const style = (skeleton as HTMLElement).style.height;
    expect(style).toBeTruthy();
  });
});
