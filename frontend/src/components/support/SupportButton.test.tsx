// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-026: the floating support button.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

let contact: { whatsapp: string | null; email: string | null } = { whatsapp: null, email: null };
const get = vi.fn(async () => ({ data: { ...contact } }));
vi.mock("../../lib/api", () => ({ api: { get: () => get() } }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
}));

import { SupportButton } from "./SupportButton";

function renderAt(path: string) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[path]}>
        <p>page</p>
        <SupportButton />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("SupportButton", () => {
  beforeEach(() => {
    get.mockClear();
  });

  it("renders nothing while no contact is set", async () => {
    contact = { whatsapp: null, email: null };
    renderAt("/login");
    await waitFor(() => expect(get).toHaveBeenCalled());
    expect(screen.queryByTestId("support-button")).toBeNull();
  });

  it("opens a card with both actions and closes on Escape", async () => {
    contact = { whatsapp: "96890000000", email: "support@example.org" };
    renderAt("/");
    const button = await screen.findByTestId("support-button");
    expect(button).toHaveAttribute("aria-label", "support.open");
    expect(button).toHaveAttribute("title", "support.open"); // AF-069: a tooltip, the button is an icon only
    expect(button).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(button);
    expect(button).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByTestId("support-whatsapp")).toHaveAttribute("href", "https://wa.me/96890000000");
    expect(screen.getByTestId("support-email")).toHaveAttribute("href", "mailto:support@example.org");
    fireEvent.keyDown(document, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(button).toHaveAttribute("aria-expanded", "false");
  });

  it("hides an empty action and closes on a tap outside", async () => {
    contact = { whatsapp: null, email: "support@example.org" };
    renderAt("/");
    fireEvent.click(await screen.findByTestId("support-button"));
    expect(screen.queryByTestId("support-whatsapp")).toBeNull();
    expect(screen.getByTestId("support-email")).toBeInTheDocument();
    fireEvent.pointerDown(screen.getByText("page"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("is not shown inside a live session room or the demo room", async () => {
    contact = { whatsapp: "96890000000", email: null };
    for (const path of ["/sessions/abc/live", "/demo"]) {
      const { unmount } = renderAt(path);
      await waitFor(() => expect(get).toHaveBeenCalled());
      expect(screen.queryByTestId("support-button")).toBeNull();
      unmount();
    }
    renderAt("/sessions/abc");
    expect(await screen.findByTestId("support-button")).toBeInTheDocument();
  });
});
