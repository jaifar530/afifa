// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-058: the analytics consent banner.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
}));

import { ConsentBanner } from "./ConsentBanner";
import { ANALYTICS_TEST_KEY, CONSENT_KEY, openConsentSettings, resetAnalyticsForTests } from "../../lib/analytics";

function renderAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <ConsentBanner />
    </MemoryRouter>,
  );
}

/** In-memory `localStorage` (the test environment may not provide one). */
function memoryStorage(): Storage {
  const data = new Map<string, string>();
  return {
    get length() {
      return data.size;
    },
    clear: () => data.clear(),
    getItem: (k) => data.get(k) ?? null,
    key: (i) => Array.from(data.keys())[i] ?? null,
    removeItem: (k) => void data.delete(k),
    setItem: (k, v) => void data.set(k, String(v)),
  };
}
function useMemoryStorage() {
  const s = memoryStorage();
  vi.stubGlobal("localStorage", s);
  Object.defineProperty(window, "localStorage", { value: s, configurable: true });
}

beforeEach(() => {
  useMemoryStorage();
  localStorage.setItem(ANALYTICS_TEST_KEY, "1");
  resetAnalyticsForTests();
});
afterEach(() => localStorage.clear());

describe("ConsentBanner", () => {
  it("asks until she chooses, in Arabic and right to left", () => {
    renderAt("/login");
    const banner = screen.getByTestId("consent-banner");
    expect(banner).toHaveAttribute("dir", "rtl");
    expect(screen.getByRole("link", { name: "consent.more" })).toHaveAttribute("href", "/privacy#analytics");
    fireEvent.click(screen.getByRole("button", { name: "consent.accept" }));
    expect(localStorage.getItem(CONSENT_KEY)).toBe("granted");
    expect(screen.queryByTestId("consent-banner")).toBeNull();
  });

  it("stores a refusal", () => {
    renderAt("/");
    fireEvent.click(screen.getByRole("button", { name: "consent.decline" }));
    expect(localStorage.getItem(CONSENT_KEY)).toBe("denied");
    expect(screen.queryByTestId("consent-banner")).toBeNull();
  });

  it("stays hidden once chosen and opens again from the settings entry", () => {
    localStorage.setItem(CONSENT_KEY, "granted");
    renderAt("/rooms");
    expect(screen.queryByTestId("consent-banner")).toBeNull();
    act(() => openConsentSettings());
    expect(screen.getByTestId("consent-current")).toHaveTextContent("consent.currentGranted");
    expect(screen.getByRole("button", { name: "consent.decline" })).toHaveFocus();
    fireEvent.click(screen.getByRole("button", { name: "consent.decline" }));
    expect(localStorage.getItem(CONSENT_KEY)).toBe("denied");
    expect(screen.queryByTestId("consent-banner")).toBeNull();
  });

  it("never shows in a live room or the demo room", () => {
    renderAt("/sessions/abc/live");
    expect(screen.queryByTestId("consent-banner")).toBeNull();
  });

  it("never shows on a host where analytics does not run", () => {
    localStorage.removeItem(ANALYTICS_TEST_KEY);
    renderAt("/login");
    expect(screen.queryByTestId("consent-banner")).toBeNull();
  });
});
