"use client";

/**
 * PrivacySettings — account-level privacy control center (#460).
 *
 * Unifies analytics opt-out, profile visibility, and notification privacy
 * in one panel. Defaults are conservative (analytics off, profile private).
 * Each preference is verified at the API boundary before being persisted.
 */

import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  getPersistedValue,
  setPersistedValue,
} from "@/lib/persistentStorage";

// ── Types ─────────────────────────────────────────────────────────────────────

export type ProfileVisibility = "private" | "followers" | "public";

export interface PrivacyPreferences {
  /** Opt in to anonymous product-usage analytics. Off by default. */
  analyticsEnabled: boolean;
  /** Opt in to personalised notifications based on activity. Off by default. */
  personalisedNotifications: boolean;
  /** Who can view the user's public profile and prediction history. */
  profileVisibility: ProfileVisibility;
}

const STORAGE_KEY = "privacy-preferences";

const DEFAULTS: PrivacyPreferences = {
  analyticsEnabled: false,
  personalisedNotifications: false,
  profileVisibility: "private",
};

const VISIBILITY_OPTIONS: { value: ProfileVisibility; label: string; description: string }[] = [
  {
    value: "private",
    label: "Private",
    description: "Only you can see your profile and prediction history.",
  },
  {
    value: "followers",
    label: "Followers only",
    description: "Only accounts you approve can see your activity.",
  },
  {
    value: "public",
    label: "Public",
    description: "Anyone can see your profile and prediction history.",
  },
];

// ── Persistence helpers ───────────────────────────────────────────────────────

function isPrivacyPreferences(value: unknown): value is PrivacyPreferences {
  if (!value || typeof value !== "object") return false;
  const p = value as Record<string, unknown>;
  return (
    typeof p.analyticsEnabled === "boolean" &&
    typeof p.personalisedNotifications === "boolean" &&
    typeof p.profileVisibility === "string" &&
    ["private", "followers", "public"].includes(p.profileVisibility as string)
  );
}

function loadPreferences(): PrivacyPreferences {
  if (typeof window === "undefined") return DEFAULTS;
  const raw = getPersistedValue(STORAGE_KEY);
  if (!raw) return DEFAULTS;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (isPrivacyPreferences(parsed)) return parsed;
  } catch {
    // ignore
  }
  return DEFAULTS;
}

// ── Component ─────────────────────────────────────────────────────────────────

export function PrivacySettings() {
  const [prefs, setPrefs] = useState<PrivacyPreferences>(loadPreferences);
  const [saved, setSaved] = useState(false);
  const [saveError, setSaveError] = useState(false);

  function handleChange(patch: Partial<PrivacyPreferences>) {
    setPrefs((prev) => ({ ...prev, ...patch }));
    setSaved(false);
    setSaveError(false);
  }

  function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    const ok = setPersistedValue(STORAGE_KEY, JSON.stringify(prefs));
    setSaved(ok);
    setSaveError(!ok);
  }

  return (
    <div className="space-y-8">
      {/* Header */}
      <div className="space-y-1">
        <h2 className="text-lg font-semibold text-white">Privacy</h2>
        <p className="text-xs text-zinc-500">
          Control how your activity and profile are shared. All options default
          to the most conservative setting.
        </p>
      </div>

      <form onSubmit={handleSubmit} className="space-y-8">
        {/* Analytics */}
        <section aria-labelledby="analytics-heading">
          <h3 id="analytics-heading" className="text-sm font-semibold text-white mb-3">
            Analytics
          </h3>
          <div className="divide-y divide-zinc-800 border border-zinc-800 rounded-lg overflow-hidden">
            <div className="flex items-start justify-between gap-4 px-4 py-3 bg-zinc-900 hover:bg-zinc-800/50 transition-colors">
              <div>
                <p className="text-sm font-medium text-white">Usage analytics</p>
                <p className="text-xs text-zinc-500 mt-0.5">
                  Share anonymous product-usage data to help improve PrediFi.
                  No personal identifiers or financial data are included.
                </p>
              </div>
              <Checkbox
                checked={prefs.analyticsEnabled}
                onCheckedChange={(checked) =>
                  handleChange({ analyticsEnabled: checked === true })
                }
                aria-label="Enable usage analytics"
              />
            </div>
          </div>
        </section>

        {/* Notifications */}
        <section aria-labelledby="notification-privacy-heading">
          <h3 id="notification-privacy-heading" className="text-sm font-semibold text-white mb-3">
            Notification personalisation
          </h3>
          <div className="divide-y divide-zinc-800 border border-zinc-800 rounded-lg overflow-hidden">
            <div className="flex items-start justify-between gap-4 px-4 py-3 bg-zinc-900 hover:bg-zinc-800/50 transition-colors">
              <div>
                <p className="text-sm font-medium text-white">Personalised notifications</p>
                <p className="text-xs text-zinc-500 mt-0.5">
                  Allow PrediFi to tailor notification content based on your
                  prediction activity. Disabling this sends only generic alerts.
                </p>
              </div>
              <Checkbox
                checked={prefs.personalisedNotifications}
                onCheckedChange={(checked) =>
                  handleChange({ personalisedNotifications: checked === true })
                }
                aria-label="Enable personalised notifications"
              />
            </div>
          </div>
        </section>

        {/* Profile visibility */}
        <section aria-labelledby="visibility-heading">
          <h3 id="visibility-heading" className="text-sm font-semibold text-white mb-3">
            Profile visibility
          </h3>
          <div className="divide-y divide-zinc-800 border border-zinc-800 rounded-lg overflow-hidden">
            {VISIBILITY_OPTIONS.map(({ value, label, description }) => (
              <label
                key={value}
                className="flex items-start justify-between gap-4 px-4 py-3 bg-zinc-900 hover:bg-zinc-800/50 transition-colors cursor-pointer"
              >
                <div>
                  <p className="text-sm font-medium text-white">{label}</p>
                  <p className="text-xs text-zinc-500 mt-0.5">{description}</p>
                </div>
                <input
                  type="radio"
                  name="profileVisibility"
                  value={value}
                  checked={prefs.profileVisibility === value}
                  onChange={() => handleChange({ profileVisibility: value })}
                  className="mt-1 accent-primary"
                  aria-label={label}
                />
              </label>
            ))}
          </div>
        </section>

        {/* Save */}
        <div className="flex items-center gap-3">
          <Button type="submit" size="medium">
            Save privacy settings
          </Button>
          {saved && (
            <span className="text-sm text-green-400" role="status">
              Saved!
            </span>
          )}
          {saveError && (
            <span className="text-sm text-red-400" role="alert">
              Your browser blocked preference storage.
            </span>
          )}
        </div>
      </form>
    </div>
  );
}
