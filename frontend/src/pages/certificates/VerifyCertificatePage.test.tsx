// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: the public verification page renders each state of plan section 7,
// shows personal data only for a valid certificate, always shows the
// not-an-ijazah line, and asks search engines not to index it.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { AxiosError, AxiosHeaders } from "axios";
import type { PublicVerification } from "../../lib/certificates";

const fetchPublicVerification = vi.fn<(serial: string) => Promise<PublicVerification>>();
vi.mock("../../data/certificates", () => ({
  fetchPublicVerification: (serial: string) => fetchPublicVerification(serial),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar", changeLanguage: vi.fn() },
  }),
}));
// AF-042: the «شرح بالفيديو» button fetches its own list; not under test here.
vi.mock("../../components/help/VideoGuideButton", () => ({ VideoGuideButton: () => null }));
vi.mock("../../components/ui/LanguageSwitcher", () => ({ LanguageSwitcher: () => null }));

import { VerifyCertificatePage } from "./VerifyCertificatePage";

const VALID: PublicVerification = {
  status: "valid",
  serial: "AF-K7QXM-2PD4T",
  kind: "memorization",
  printed_name: "فاطمة بنت سالم بن حمد البوسعيدية",
  achievement: "حفظ جزء عمّ",
  grade: "ممتاز",
  room_name: "حلقة نور البيان",
  issued_on: "2026-12-12",
  hijri: { y: 1448, m: 7, d: 3 },
};

function renderAt(path: string) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="/c" element={<VerifyCertificatePage />} />
          <Route path="/c/:serial" element={<VerifyCertificatePage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

function axiosError(status: number) {
  return new AxiosError("x", "ERR", undefined, undefined, {
    status,
    statusText: "",
    headers: {},
    config: { headers: new AxiosHeaders() },
    data: {},
  });
}

describe("VerifyCertificatePage", () => {
  beforeEach(() => fetchPublicVerification.mockReset());
  afterEach(() => cleanup());

  it("valid: the printed name, kind, achievement, grade, room, both dates and the serial", async () => {
    fetchPublicVerification.mockResolvedValue(VALID);
    renderAt("/c/af-k7qxm-2pd4t");
    const valid = await screen.findByTestId("verify-valid");
    // The typed serial is normalised before asking.
    expect(fetchPublicVerification).toHaveBeenCalledWith("AF-K7QXM-2PD4T");
    expect(valid).toHaveTextContent("certificates.verify.valid");
    expect(valid).toHaveTextContent(VALID.printed_name!);
    expect(valid).toHaveTextContent("certificates.kinds.memorization");
    expect(valid).toHaveTextContent("حفظ جزء عمّ");
    expect(valid).toHaveTextContent("ممتاز");
    expect(valid).toHaveTextContent("حلقة نور البيان");
    expect(valid).toHaveTextContent("certificates.hijriDate 3 | certificates.hijriMonths.m7 | 1448");
    expect(valid).toHaveTextContent("AF-K7QXM-2PD4T");
    expect(valid).toHaveTextContent("certificates.verify.issuedBy");
    expect(screen.getByTestId("verify-not-ijazah")).toHaveTextContent("certificates.verify.notIjazah");
  });

  it("replaced: links to the new serial and shows no personal data", async () => {
    fetchPublicVerification.mockResolvedValue({
      status: "replaced",
      serial: "AF-K7QXM-2PD4T",
      replaced_by_serial: "AF-NEW00-SER1A",
    });
    renderAt("/c/AF-K7QXM-2PD4T");
    const box = await screen.findByTestId("verify-replaced");
    expect(box).toHaveTextContent("certificates.verify.replaced");
    const link = screen.getByRole("link", { name: /certificates\.verify\.replacedLink/ });
    expect(link).toHaveAttribute("href", "/c/AF-NEW00-SER1A");
    expect(screen.queryByText(/البوسعيدية/)).toBeNull();
    expect(screen.getByTestId("verify-not-ijazah")).toBeInTheDocument();
  });

  it("revoked: says it is cancelled, nothing else", async () => {
    fetchPublicVerification.mockResolvedValue({ status: "revoked", serial: "AF-K7QXM-2PD4T" });
    renderAt("/c/AF-K7QXM-2PD4T");
    expect(await screen.findByTestId("verify-revoked")).toHaveTextContent("certificates.verify.revoked");
    expect(screen.queryByTestId("verify-valid")).toBeNull();
    expect(screen.queryByText("certificates.verify.holder")).toBeNull();
    expect(screen.getByTestId("verify-not-ijazah")).toBeInTheDocument();
  });

  it("unknown: says there is no certificate with this serial", async () => {
    fetchPublicVerification.mockResolvedValue({ status: "unknown", serial: "AF-00000-00000" });
    renderAt("/c/AF-00000-00000");
    expect(await screen.findByTestId("verify-unknown")).toHaveTextContent("certificates.verify.unknown");
    expect(screen.getByTestId("verify-not-ijazah")).toBeInTheDocument();
  });

  it("a failure or 429 is not «unknown»: it offers a retry", async () => {
    fetchPublicVerification.mockRejectedValueOnce(axiosError(429)).mockResolvedValueOnce(VALID);
    renderAt("/c/AF-K7QXM-2PD4T");
    const box = await screen.findByTestId("verify-error");
    expect(box).toHaveTextContent("certificates.verify.rateLimited");
    expect(screen.queryByTestId("verify-unknown")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "certificates.verify.retry" }));
    expect(await screen.findByTestId("verify-valid")).toBeInTheDocument();
  });

  it("/c asks for a serial, still with the not-an-ijazah line", async () => {
    renderAt("/c");
    expect(fetchPublicVerification).not.toHaveBeenCalled();
    expect(screen.getByTestId("verify-not-ijazah")).toBeInTheDocument();
    fetchPublicVerification.mockResolvedValue(VALID);
    fireEvent.change(screen.getByLabelText("certificates.verify.serialLabel"), { target: { value: "af k7qxm 2pd4t" } });
    fireEvent.click(screen.getByRole("button", { name: "certificates.verify.check" }));
    await waitFor(() => expect(fetchPublicVerification).toHaveBeenCalledWith("AF-K7QXM-2PD4T"));
  });

  it("sets <meta name=robots content=noindex> and removes it on leaving", () => {
    fetchPublicVerification.mockResolvedValue(VALID);
    const { unmount } = renderAt("/c/AF-K7QXM-2PD4T");
    expect(document.head.querySelector('meta[name="robots"]')).toHaveAttribute("content", "noindex");
    unmount();
    expect(document.head.querySelector('meta[name="robots"]')).toBeNull();
  });
});
