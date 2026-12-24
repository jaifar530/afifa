// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: the builder. Below 1024 px it sends her to a computer; above, it
// loads the template, draws a box per element over the server's image, shows
// the server's warnings on the element, adds new elements centred, and moves
// the selected one with the arrow keys (0.5 mm, Shift 5 mm).

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { CertificateDoc } from "../../../lib/certificates";

let wide = true;

const DOC: CertificateDoc = {
  v: 1,
  page: { width_mm: 297, height_mm: 210, background_color: "#FFFFFF" },
  digits: "arabic_indic",
  elements: [
    {
      id: "t1",
      type: "text",
      x: 20,
      y: 78,
      w: 257,
      h: 22,
      text: "{{student_full_name}}",
      font: "Amiri",
      weight: 700,
      size_pt: 34,
      min_size_pt: 16,
      color: "#8A6200",
      align: "center",
      direction: "rtl",
      line_height: 1.5,
      max_lines: 1,
      shrink: true,
      opacity: 1,
    },
    { id: "q1", type: "qr", x: 255, y: 168, size: 26, color: "#1A1A1A", background: "#FFFFFF" },
  ],
};

// AF-047: «الأميرات يُصدرن الشهادات» in «صلاحيات الأدوار» (undefined: no answer).
let teacherSwitch: boolean | undefined;

const get = vi.fn<(url: string) => Promise<{ data: unknown }>>(async (url) => {
  if (url === "admin/role-settings" && teacherSwitch !== undefined) {
    return { data: { switches: [{ key: "teacher_issue_certificates", enabled: teacherSwitch, default: false }] } };
  }
  if (url === "certificate-templates/tpl-1") {
    return {
      data: {
        id: "tpl-1",
        name: "Classic",
        kind: "completion",
        status: "draft",
        teachers_can_issue: false,
        version: 3,
        doc: DOC,
        created_at: "",
        updated_at: "",
      },
    };
  }
  return { data: [] };
});
const post = vi.fn<(url: string, body?: unknown) => Promise<{ data: unknown }>>(async (url) => {
  if (url === "certificate-templates/preview") {
    return {
      data: {
        png_base64: "AAA",
        width_px: 1400,
        height_px: 990,
        boxes: [
          { id: "t1", x: 20, y: 78, w: 257, h: 22, lines: 1, size_pt: 16, overflow: true, missing_glyphs: null },
          { id: "q1", x: 255, y: 168, w: 26, h: 26, lines: 0, size_pt: 0, overflow: false, missing_glyphs: null },
        ],
        errors: [],
      },
    };
  }
  return { data: null };
});
const put = vi.fn(async () => ({ data: null }));

vi.mock("../../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    post: (url: string, body?: unknown) => post(url, body),
    put: () => put(),
  },
  getApiBaseUrl: () => "/api",
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { TemplateBuilderPage } from "./TemplateBuilderPage";

function renderBuilder() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/admin/certificates/templates/tpl-1"]}>
        <Routes>
          <Route path="/admin/certificates/templates/:id" element={<TemplateBuilderPage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("TemplateBuilderPage", () => {
  beforeEach(() => {
    get.mockClear();
    post.mockClear();
    Object.defineProperty(window, "matchMedia", {
      writable: true,
      configurable: true,
      value: (query: string) => ({
        matches: wide,
        media: query,
        addEventListener: () => {},
        removeEventListener: () => {},
      }),
    });
  });
  afterEach(() => {
    wide = true;
    teacherSwitch = undefined;
  });

  it("says under «يمكن للأميرات الإصدار» that the role switch is off (AF-047)", async () => {
    teacherSwitch = false;
    renderBuilder();
    await screen.findByTestId("builder-box-t1");
    expect(await screen.findByTestId("teachers-issue-off-hint")).toHaveTextContent(
      "certificates.builder.props.teachersIssueOff",
    );
  });

  it("has no such note while أميرات may issue (AF-047)", async () => {
    teacherSwitch = true;
    renderBuilder();
    await screen.findByTestId("builder-box-t1");
    await waitFor(() => expect(get).toHaveBeenCalledWith("admin/role-settings"));
    expect(screen.queryByTestId("teachers-issue-off-hint")).toBeNull();
  });

  it("below 1024 px says the designer works on a computer, with a link back", () => {
    wide = false;
    renderBuilder();
    const notice = screen.getByTestId("builder-narrow");
    expect(notice).toHaveTextContent("certificates.builder.narrow");
    expect(within(notice).getByRole("link", { name: "certificates.builder.back" })).toHaveAttribute(
      "href",
      "/admin/certificates",
    );
    expect(get).not.toHaveBeenCalled();
  });

  it("draws the server image with a box per element and shows its warnings", async () => {
    renderBuilder();
    expect(await screen.findByTestId("builder-box-t1")).toBeInTheDocument();
    expect(screen.getByTestId("builder-box-q1")).toBeInTheDocument();
    await waitFor(() =>
      expect(screen.getByTestId("builder-preview-image")).toHaveAttribute("src", "data:image/png;base64,AAA"),
    );
    // The preview was asked for the loaded document.
    const body = post.mock.calls.find(([url]) => url === "certificate-templates/preview")?.[1] as { doc: CertificateDoc };
    expect(body.doc.elements.map((e) => e.id)).toEqual(["t1", "q1"]);
    expect(await screen.findByTestId("element-warning-t1-overflow")).toHaveTextContent("certificates.builder.warnings.overflow");
    expect(screen.getByTestId("builder-box-warning-t1")).toBeInTheDocument();
    expect(screen.queryByTestId("element-warning-q1-overflow")).toBeNull();
  });

  // AF-069: the browser saves the sample without a word; the page says so.
  it("says that the PDF was downloaded", async () => {
    URL.createObjectURL = vi.fn(() => "blob:pdf");
    URL.revokeObjectURL = vi.fn();
    renderBuilder();
    await screen.findByTestId("builder-box-t1");
    expect(screen.queryByText("certificates.builder.pdfDownloaded")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "certificates.builder.toolbar.previewPdf" }));
    expect(await screen.findByText("certificates.builder.pdfDownloaded")).toHaveAttribute("role", "status");
    expect(get).toHaveBeenCalledWith("certificate-templates/tpl-1/preview.pdf");
  });

  it("adds a text block centred and moves the selected element with the arrow keys", async () => {
    renderBuilder();
    await screen.findByTestId("builder-box-t1");
    fireEvent.click(screen.getByTestId("add-text"));
    const box = await screen.findByTestId("builder-box-t2");
    expect(box).toHaveAttribute("data-x", "20");
    expect(box).toHaveAttribute("aria-pressed", "true");

    fireEvent.click(within(screen.getByTestId("element-row-q1")).getByRole("button", { name: "certificates.builder.types.qr" }));
    fireEvent.keyDown(window, { key: "ArrowRight" });
    expect(screen.getByTestId("builder-box-q1")).toHaveAttribute("data-x", "255.5");
    fireEvent.keyDown(window, { key: "ArrowLeft", shiftKey: true });
    expect(screen.getByTestId("builder-box-q1")).toHaveAttribute("data-x", "250.5");
    // Undo puts it back (repeated nudges of one element are one step).
    fireEvent.click(screen.getByRole("button", { name: "certificates.builder.toolbar.undo" }));
    expect(screen.getByTestId("builder-box-q1")).toHaveAttribute("data-x", "255");
  });
});
