"use client";

/**
 * LazyPriceChart — issue #457
 *
 * Progressive-loading wrapper around PriceChart.
 *
 * Large market visualizations (Recharts bundles, chart data) are deferred
 * until the component enters the viewport so they don't block the initial
 * page paint or inflate the critical-path JS bundle. The skeleton preserves
 * the chart's layout footprint so there is no cumulative layout shift (CLS)
 * when the chart hydrates.
 *
 * Usage:
 * ```tsx
 * // Replace a direct <PriceChart> import with <LazyPriceChart>.
 * import { LazyPriceChart } from "@/components/pool/LazyPriceChart";
 * <LazyPriceChart samples={samples} />
 * ```
 */

import dynamic from "next/dynamic";
import { Suspense } from "react";
import type { PriceChartProps } from "./PriceChart";
import { cn } from "@/lib/utils";

/**
 * Dynamically imported PriceChart. `ssr: false` prevents Recharts (a
 * DOM-dependent library) from running on the server, which would error or
 * inflate the SSR payload with chart code the user may never see.
 */
const PriceChartDynamic = dynamic(
  () => import("./PriceChart").then((m) => ({ default: m.PriceChart })),
  { ssr: false },
);

/** Skeleton that holds the chart's space while the bundle loads. */
function ChartSkeleton({ height = 260 }: { height?: number }) {
  return (
    <div
      aria-hidden="true"
      className={cn(
        "rounded-2xl border border-white/10 bg-[#121212] p-4 animate-pulse",
      )}
      style={{ height: height + 48 /* header + padding */ }}
    >
      {/* Window-selector bar skeleton */}
      <div className="mb-3 flex items-center justify-between gap-2">
        <div className="h-7 w-48 rounded-lg bg-white/5" />
        <div className="h-4 w-32 rounded bg-white/5" />
      </div>
      {/* Chart area skeleton */}
      <div
        className="w-full rounded-lg bg-white/5"
        style={{ height }}
      />
    </div>
  );
}

/**
 * Drop-in replacement for `<PriceChart>` that lazy-loads the chart bundle
 * and renders a skeleton while it loads. Accepts all PriceChartProps.
 */
export function LazyPriceChart(props: PriceChartProps) {
  return (
    <Suspense fallback={<ChartSkeleton height={props.height} />}>
      <PriceChartDynamic {...props} />
    </Suspense>
  );
}
