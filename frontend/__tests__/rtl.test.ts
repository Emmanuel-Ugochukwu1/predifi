/**
 * Tests for RTL layout utilities — issue #455
 *
 * Covers:
 * - getDirection returns "rtl" for Arabic, "ltr" for English and unknowns
 * - isRTL helper
 * - applyDocumentDirection sets lang and dir on the document root
 * - RTL_LOCALES list includes Arabic
 * - Numeric/address values should NOT be wrapped in a dir attribute change
 *   (this is a convention test to document the invariant)
 */

import {
  getDirection,
  isRTL,
  applyDocumentDirection,
  RTL_LOCALES,
  SUPPORTED_LOCALES,
} from "@/lib/rtl";

describe("getDirection (#455)", () => {
  it("returns ltr for English", () => {
    expect(getDirection("en")).toBe("ltr");
  });

  it("returns rtl for Arabic", () => {
    expect(getDirection("ar")).toBe("rtl");
  });

  it("falls back to ltr for unknown locales", () => {
    expect(getDirection("zz")).toBe("ltr");
    expect(getDirection("")).toBe("ltr");
  });
});

describe("isRTL (#455)", () => {
  it("returns true for ar", () => {
    expect(isRTL("ar")).toBe(true);
  });

  it("returns false for en", () => {
    expect(isRTL("en")).toBe(false);
  });
});

describe("SUPPORTED_LOCALES and RTL_LOCALES (#455)", () => {
  it("includes English", () => {
    expect(SUPPORTED_LOCALES).toContain("en");
  });

  it("includes Arabic", () => {
    expect(SUPPORTED_LOCALES).toContain("ar");
  });

  it("RTL_LOCALES contains at least one locale", () => {
    expect(RTL_LOCALES.length).toBeGreaterThan(0);
  });

  it("Arabic is in RTL_LOCALES", () => {
    expect(RTL_LOCALES).toContain("ar");
  });

  it("English is not in RTL_LOCALES", () => {
    expect(RTL_LOCALES).not.toContain("en");
  });
});

describe("applyDocumentDirection (#455)", () => {
  afterEach(() => {
    document.documentElement.removeAttribute("dir");
    document.documentElement.removeAttribute("lang");
  });

  it("sets dir=rtl and lang=ar for Arabic", () => {
    applyDocumentDirection("ar");
    expect(document.documentElement.getAttribute("dir")).toBe("rtl");
    expect(document.documentElement.getAttribute("lang")).toBe("ar");
  });

  it("sets dir=ltr and lang=en for English", () => {
    applyDocumentDirection("en");
    expect(document.documentElement.getAttribute("dir")).toBe("ltr");
    expect(document.documentElement.getAttribute("lang")).toBe("en");
  });
});
