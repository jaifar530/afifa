// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-050: accepting an invitation link is a direct write (not a mutation), so it
// refreshes the «ابدئي من هنا» facts itself.

import { render, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";

const post = vi.fn();
const invalidateQueries = vi.fn();

vi.mock("../../lib/api", () => ({ api: { post: (...a: unknown[]) => post(...a) } }));
vi.mock("../../lib/queryClient", () => ({ queryClient: { invalidateQueries: (...a: unknown[]) => invalidateQueries(...a) } }));
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (k: string) => k }) }));
vi.mock("../../stores/authStore", () => ({
  useAuthStore: (sel: (s: { user: { id: string } }) => unknown) => sel({ user: { id: "u1" } }),
}));

import { ShareAcceptPage } from "./ShareAcceptPage";

function renderAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path="/s/:token" element={<ShareAcceptPage />} />
        <Route path="*" element={<p>landed</p>} />
      </Routes>
    </MemoryRouter>,
  );
}

describe("ShareAcceptPage (AF-050)", () => {
  beforeEach(() => {
    post.mockReset();
    invalidateQueries.mockReset();
  });

  it("refreshes the guidance facts after the link is accepted", async () => {
    post.mockResolvedValue({ data: { target_type: "room", target_id: "r1", route: "/rooms/r1", joined: true } });
    const view = renderAt("/s/abc");
    await waitFor(() => expect(view.getByText("landed")).toBeTruthy());
    expect(invalidateQueries).toHaveBeenCalledWith({ queryKey: ["guidance"] });
  });

  it("does not refresh them when the link is refused", async () => {
    post.mockRejectedValue(new Error("nope"));
    renderAt("/s/abc");
    await waitFor(() => expect(post).toHaveBeenCalled());
    await new Promise((r) => setTimeout(r, 20));
    expect(invalidateQueries).not.toHaveBeenCalled();
  });
});
