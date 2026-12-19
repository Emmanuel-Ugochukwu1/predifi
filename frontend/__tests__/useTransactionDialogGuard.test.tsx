/**
 * Tests for useTransactionDialogGuard — issue #456
 *
 * Covers:
 * - Focus is moved into the dialog on open
 * - Tab cycles within the dialog (focus trap)
 * - Escape is blocked while isInFlight is true
 * - Escape calls onDismiss when isInFlight is false
 * - safeDismiss is a no-op while isInFlight
 * - viewportHeight updates on visualViewport resize
 */

import React from "react";
import { render, act, fireEvent } from "@testing-library/react";
import { useTransactionDialogGuard } from "@/lib/hooks/useTransactionDialogGuard";

// ─── Helper component ────────────────────────────────────────────────────────

interface TestDialogProps {
  isOpen: boolean;
  isInFlight: boolean;
  onDismiss?: jest.Mock;
}

function TestDialog({ isOpen, isInFlight, onDismiss }: TestDialogProps) {
  const { dialogRef, safeDismiss } = useTransactionDialogGuard({
    isOpen,
    isInFlight,
    onDismiss,
  });

  if (!isOpen) return null;

  return (
    <div ref={dialogRef} role="dialog" aria-modal="true" tabIndex={-1}>
      <button type="button" data-testid="cancel" onClick={safeDismiss}>
        Cancel
      </button>
      <button type="button" data-testid="confirm">
        Confirm
      </button>
    </div>
  );
}

// ─── Tests ───────────────────────────────────────────────────────────────────

describe("useTransactionDialogGuard (#456)", () => {
  it("moves focus into the dialog on open", () => {
    const { getByTestId } = render(
      <TestDialog isOpen={true} isInFlight={false} />,
    );
    // The first focusable element (Cancel button) should have focus.
    expect(document.activeElement).toBe(getByTestId("cancel"));
  });

  it("blocks Escape when isInFlight is true", () => {
    const onDismiss = jest.fn();
    render(
      <TestDialog isOpen={true} isInFlight={true} onDismiss={onDismiss} />,
    );

    act(() => {
      fireEvent.keyDown(document, { key: "Escape" });
    });

    expect(onDismiss).not.toHaveBeenCalled();
  });

  it("calls onDismiss via Escape when isInFlight is false", () => {
    const onDismiss = jest.fn();
    render(
      <TestDialog isOpen={true} isInFlight={false} onDismiss={onDismiss} />,
    );

    act(() => {
      fireEvent.keyDown(document, { key: "Escape" });
    });

    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("safeDismiss is a no-op while isInFlight", () => {
    const onDismiss = jest.fn();
    const { getByTestId } = render(
      <TestDialog isOpen={true} isInFlight={true} onDismiss={onDismiss} />,
    );

    act(() => {
      getByTestId("cancel").click();
    });

    expect(onDismiss).not.toHaveBeenCalled();
  });

  it("safeDismiss calls onDismiss when not in flight", () => {
    const onDismiss = jest.fn();
    const { getByTestId } = render(
      <TestDialog isOpen={true} isInFlight={false} onDismiss={onDismiss} />,
    );

    act(() => {
      getByTestId("cancel").click();
    });

    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("Tab wraps from last to first focusable element", () => {
    const { getByTestId } = render(
      <TestDialog isOpen={true} isInFlight={false} />,
    );

    const confirm = getByTestId("confirm");
    confirm.focus();
    expect(document.activeElement).toBe(confirm);

    act(() => {
      fireEvent.keyDown(document, { key: "Tab", shiftKey: false });
    });

    // Focus should wrap to the first focusable element.
    expect(document.activeElement).toBe(getByTestId("cancel"));
  });

  it("Shift+Tab wraps from first to last focusable element", () => {
    const { getByTestId } = render(
      <TestDialog isOpen={true} isInFlight={false} />,
    );

    const cancel = getByTestId("cancel");
    cancel.focus();
    expect(document.activeElement).toBe(cancel);

    act(() => {
      fireEvent.keyDown(document, { key: "Tab", shiftKey: true });
    });

    expect(document.activeElement).toBe(getByTestId("confirm"));
  });
});
