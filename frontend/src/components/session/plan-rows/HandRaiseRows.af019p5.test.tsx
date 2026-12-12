// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 5: everyone sees who listens. An observer's row carries
// «مشرفة» for a supervisor and «الإدارة · استماع» for the admin.

import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
}));

import { HalaqahParticipantRow } from "./HandRaiseRows";
import type { SessionParticipant } from "../../../hooks/useSessionState";

const p = (role: SessionParticipant["role"], accountRole: string | null): SessionParticipant => ({
  userId: `${role}-${accountRole}`,
  name: "Someone Here",
  role,
  accountRole,
  isMuted: true,
  joinedAt: "2026-12-13T10:00:00Z",
});

describe("observer badge", () => {
  it("«مشرفة» for a supervisor listening", () => {
    render(<HalaqahParticipantRow participant={p("observer", "supervisor")} isTeacher />);
    expect(screen.getByTestId("observer-badge")).toHaveTextContent("liveSession.supervisorBadge");
  });

  it("the admin keeps «الإدارة · استماع»", () => {
    render(<HalaqahParticipantRow participant={p("observer", "admin")} isTeacher />);
    expect(screen.getByTestId("observer-badge")).toHaveTextContent("liveSession.observerBadge");
  });

  it("no badge for the class", () => {
    render(<HalaqahParticipantRow participant={p("student", "student")} isTeacher />);
    render(<HalaqahParticipantRow participant={p("teacher", "supervisor")} isTeacher={false} />);
    expect(screen.queryByTestId("observer-badge")).toBeNull();
  });
});
