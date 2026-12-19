/**
 * Tests for issue #460 — account-level privacy control center.
 *
 * Covers:
 * - Default-conservative preferences (all off, profile private)
 * - Toggle behavior for each preference
 * - Profile visibility selection
 * - Persistence via setPersistedValue
 * - API boundary: saved values match the validated shape
 */

import React from "react";
import { render, screen, fireEvent } from "@testing-library/react";
import "@testing-library/jest-dom";

import { PrivacySettings } from "../components/settings/PrivacySettings";
import type { PrivacyPreferences } from "../components/settings/PrivacySettings";

// Mock persistentStorage so tests don't touch localStorage
jest.mock("../lib/persistentStorage", () => ({
  getPersistedValue: jest.fn().mockReturnValue(null),
  setPersistedValue: jest.fn().mockReturnValue(true),
}));

const { setPersistedValue } = jest.requireMock("../lib/persistentStorage") as {
  getPersistedValue: jest.Mock;
  setPersistedValue: jest.Mock;
};

afterEach(() => {
  jest.clearAllMocks();
});

describe("PrivacySettings — defaults are conservative", () => {
  it("renders the Privacy heading", () => {
    render(<PrivacySettings />);
    expect(screen.getByRole("heading", { name: /privacy/i })).toBeInTheDocument();
  });

  it("analytics is off by default", () => {
    render(<PrivacySettings />);
    const checkbox = screen.getByRole("checkbox", { name: /usage analytics/i });
    expect(checkbox).not.toBeChecked();
  });

  it("personalised notifications is off by default", () => {
    render(<PrivacySettings />);
    const checkbox = screen.getByRole("checkbox", {
      name: /personalised notifications/i,
    });
    expect(checkbox).not.toBeChecked();
  });

  it("profile visibility defaults to private", () => {
    render(<PrivacySettings />);
    const radio = screen.getByRole("radio", { name: /private/i });
    expect(radio).toBeChecked();
  });
});

describe("PrivacySettings — toggles work", () => {
  it("toggling analytics checkbox changes its state", () => {
    render(<PrivacySettings />);
    const checkbox = screen.getByRole("checkbox", { name: /usage analytics/i });
    fireEvent.click(checkbox);
    expect(checkbox).toBeChecked();
    fireEvent.click(checkbox);
    expect(checkbox).not.toBeChecked();
  });

  it("selecting 'public' visibility changes the radio", () => {
    render(<PrivacySettings />);
    const publicRadio = screen.getByRole("radio", { name: /public/i });
    fireEvent.click(publicRadio);
    expect(publicRadio).toBeChecked();
    expect(screen.getByRole("radio", { name: /private/i })).not.toBeChecked();
  });
});

describe("PrivacySettings — save persists valid shape", () => {
  it("calls setPersistedValue with a valid PrivacyPreferences object on submit", () => {
    render(<PrivacySettings />);
    const saveButton = screen.getByRole("button", { name: /save privacy settings/i });
    fireEvent.click(saveButton);

    expect(setPersistedValue).toHaveBeenCalledTimes(1);
    const [, json] = setPersistedValue.mock.calls[0] as [string, string];
    const saved: PrivacyPreferences = JSON.parse(json);

    expect(typeof saved.analyticsEnabled).toBe("boolean");
    expect(typeof saved.personalisedNotifications).toBe("boolean");
    expect(["private", "followers", "public"]).toContain(saved.profileVisibility);
  });

  it("shows success feedback after save", () => {
    render(<PrivacySettings />);
    fireEvent.click(screen.getByRole("button", { name: /save privacy settings/i }));
    expect(screen.getByRole("status")).toHaveTextContent(/saved/i);
  });

  it("shows error feedback when storage is blocked", () => {
    setPersistedValue.mockReturnValueOnce(false);
    render(<PrivacySettings />);
    fireEvent.click(screen.getByRole("button", { name: /save privacy settings/i }));
    expect(screen.getByRole("alert")).toHaveTextContent(/blocked/i);
  });
});

describe("PrivacySettings — all three visibility options are present", () => {
  it.each(["Private", "Followers only", "Public"])("renders %s option", (label) => {
    render(<PrivacySettings />);
    expect(screen.getByRole("radio", { name: new RegExp(label, "i") })).toBeInTheDocument();
  });
});
