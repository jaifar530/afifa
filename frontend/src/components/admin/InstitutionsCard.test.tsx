// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-023: the institutions card on /admin/settings.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { AxiosError, AxiosHeaders } from "axios";
import ar from "../../i18n/locales/ar.json";
import en from "../../i18n/locales/en.json";
import fr from "../../i18n/locales/fr.json";

const locales = { ar, en, fr };

type Row = {
  code: string;
  name_ar: string;
  name_en: string | null;
  kind: "university" | "college" | "school";
  enabled: boolean;
  email_domains?: string[];
  users_count: number;
  created_at: string;
  updated_at: string;
};

function row(over: Partial<Row>): Row {
  return {
    code: "x",
    name_ar: "x",
    name_en: null,
    kind: "university",
    enabled: true,
    users_count: 0,
    created_at: "2026-12-13T00:00:00Z",
    updated_at: "2026-12-13T00:00:00Z",
    ...over,
  };
}

let rows: Row[] = [];
let failNext: { status: number; error: string } | null = null;

function refusal(status: number, error: string): AxiosError {
  const headers = new AxiosHeaders();
  return new AxiosError("fail", "ERR", undefined, undefined, {
    status,
    statusText: "",
    headers,
    config: { headers },
    data: { error },
  });
}

function maybeFail() {
  if (failNext) {
    const f = failNext;
    failNext = null;
    throw refusal(f.status, f.error);
  }
}

const get = vi.fn<(url: string, opts?: unknown) => Promise<{ data: Row[] }>>(async () => ({
  data: rows.map((r) => ({ ...r })),
}));
const post = vi.fn(async (_url: string, body: Partial<Row>) => {
  maybeFail();
  const created = row({ ...body, code: "inst_0000aaaa", enabled: body.enabled ?? true });
  rows = [...rows, created];
  return { data: created };
});
const put = vi.fn(async (url: string, body: Partial<Row>) => {
  maybeFail();
  const code = url.split("/").pop()!;
  rows = rows.map((r) => (r.code === code ? { ...r, ...body, name_en: body.name_en === "" ? null : (body.name_en ?? r.name_en) } : r));
  return { data: rows.find((r) => r.code === code)! };
});
const del = vi.fn(async (url: string) => {
  maybeFail();
  const code = url.split("/").pop()!;
  rows = rows.filter((r) => r.code !== code);
  return { data: null };
});

vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
    post: (url: string, body: Partial<Row>) => post(url, body),
    put: (url: string, body: Partial<Row>) => put(url, body),
    delete: (url: string) => del(url),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && "count" in opts ? `${key}:${String(opts.count)}` : key,
    i18n: { language: "ar" },
  }),
}));

import { InstitutionsCard } from "./InstitutionsCard";

function renderCard() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <InstitutionsCard />
    </QueryClientProvider>,
  );
}

const SHARQIYAH = row({
  code: "a_sharqiyah",
  name_ar: "جامعة الشرقية",
  name_en: "A'Sharqiyah University",
  users_count: 12,
});
const SCHOOL = row({ code: "inst_5c400001", name_ar: "مدرسة الأمل", kind: "school", enabled: false });

describe("InstitutionsCard", () => {
  beforeEach(() => {
    rows = [SHARQIYAH, SCHOOL];
    failNext = null;
    for (const fn of [get, post, put, del]) fn.mockClear();
  });

  it("lists names, type, state and users; delete only when no user has it", async () => {
    renderCard();
    expect(screen.getByText("institutions.title")).toBeInTheDocument();
    const first = await screen.findByTestId("institution-row-a_sharqiyah");
    expect(get).toHaveBeenCalledWith("admin/institutions", expect.anything());
    expect(within(first).getByText("جامعة الشرقية")).toBeInTheDocument();
    expect(within(first).getByText("A'Sharqiyah University")).toBeInTheDocument();
    expect(within(first).getByText("institutions.kind.university")).toBeInTheDocument();
    expect(within(first).getByTestId("institution-users-count")).toHaveTextContent("institutions.usersCount:12");
    expect(within(first).getByRole("switch")).toHaveAttribute("aria-checked", "true");
    expect(within(first).getByRole("switch")).toHaveTextContent("institutions.state.enabled");
    expect(within(first).queryByRole("button", { name: "institutions.actions.delete" })).toBeNull();

    const second = screen.getByTestId("institution-row-inst_5c400001");
    expect(within(second).getByText("institutions.kind.school")).toBeInTheDocument();
    expect(within(second).getByRole("switch")).toHaveAttribute("aria-checked", "false");
    expect(within(second).getByRole("switch")).toHaveTextContent("institutions.state.disabled");
    expect(within(second).getByRole("button", { name: "institutions.actions.delete" })).toBeInTheDocument();
  });

  it("adds an institution (disabled when the box is unticked)", async () => {
    renderCard();
    await screen.findByTestId("institution-row-a_sharqiyah");
    const form = screen.getByTestId("institution-add-form");
    const enabledBox = within(form).getByRole("checkbox", { name: "institutions.fields.enabled" });
    expect(enabledBox).toBeChecked();
    fireEvent.change(within(form).getByLabelText("institutions.fields.nameAr"), {
      target: { value: "  كلية البيان " },
    });
    fireEvent.change(within(form).getByLabelText("institutions.fields.kind"), { target: { value: "college" } });
    fireEvent.click(enabledBox);
    fireEvent.click(within(form).getByRole("button", { name: "institutions.actions.add" }));

    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("admin/institutions", {
        name_ar: "كلية البيان",
        name_en: null,
        kind: "college",
        enabled: false,
        email_domains: [],
      }),
    );
    expect(await screen.findByRole("status")).toHaveTextContent("institutions.messages.added");
    expect(await screen.findByTestId("institution-row-inst_0000aaaa")).toBeInTheDocument();
    expect(within(form).getByLabelText("institutions.fields.nameAr")).toHaveValue("");
  });

  it("refuses a too short Arabic name without calling the API", async () => {
    renderCard();
    await screen.findByTestId("institution-row-a_sharqiyah");
    const form = screen.getByTestId("institution-add-form");
    fireEvent.change(within(form).getByLabelText("institutions.fields.nameAr"), { target: { value: "ك" } });
    fireEvent.click(within(form).getByRole("button", { name: "institutions.actions.add" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("institutions.errors.invalid_name");
    expect(post).not.toHaveBeenCalled();
  });

  it("shows a clear message for a duplicate name", async () => {
    renderCard();
    await screen.findByTestId("institution-row-a_sharqiyah");
    const form = screen.getByTestId("institution-add-form");
    fireEvent.change(within(form).getByLabelText("institutions.fields.nameAr"), { target: { value: "جامعة الشرقية" } });
    failNext = { status: 409, error: "duplicate_institution" };
    fireEvent.click(within(form).getByRole("button", { name: "institutions.actions.add" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("institutions.errors.duplicate_institution");
  });

  it("enables and disables with the switch", async () => {
    renderCard();
    const second = await screen.findByTestId("institution-row-inst_5c400001");
    fireEvent.click(within(second).getByRole("switch"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/institutions/inst_5c400001", { enabled: true }));
    await waitFor(() =>
      expect(within(screen.getByTestId("institution-row-inst_5c400001")).getByRole("switch")).toHaveAttribute(
        "aria-checked",
        "true",
      ),
    );
  });

  it("shows the last-enabled refusal", async () => {
    rows = [SHARQIYAH];
    renderCard();
    const first = await screen.findByTestId("institution-row-a_sharqiyah");
    failNext = { status: 409, error: "last_enabled_institution" };
    fireEvent.click(within(first).getByRole("switch"));
    expect(await screen.findByRole("alert")).toHaveTextContent("institutions.errors.last_enabled_institution");
    expect(within(screen.getByTestId("institution-row-a_sharqiyah")).getByRole("switch")).toHaveAttribute(
      "aria-checked",
      "true",
    );
  });

  it("edits inline: names and type", async () => {
    renderCard();
    const first = await screen.findByTestId("institution-row-a_sharqiyah");
    fireEvent.click(within(first).getByRole("button", { name: "institutions.actions.edit" }));
    const editing = screen.getByTestId("institution-row-a_sharqiyah");
    fireEvent.change(within(editing).getByLabelText("institutions.fields.nameEn"), { target: { value: "" } });
    fireEvent.change(within(editing).getByLabelText("institutions.fields.kind"), { target: { value: "college" } });
    fireEvent.click(within(editing).getByRole("button", { name: "institutions.actions.save" }));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("admin/institutions/a_sharqiyah", {
        name_ar: "جامعة الشرقية",
        name_en: "",
        kind: "college",
        email_domains: [],
      }),
    );
    await waitFor(() =>
      expect(
        within(screen.getByTestId("institution-row-a_sharqiyah")).getByText("institutions.kind.college"),
      ).toBeInTheDocument(),
    );
    expect(screen.queryByText("A'Sharqiyah University")).toBeNull();
  });

  it("AF-024: warns on an enabled institution without e-mail domains, not on a disabled one", async () => {
    rows = [{ ...SHARQIYAH, email_domains: [] }, SCHOOL];
    renderCard();
    const first = await screen.findByTestId("institution-row-a_sharqiyah");
    expect(within(first).getByTestId("institution-domains-missing")).toHaveTextContent(
      "institutions.domainsMissingWarning",
    );
    const school = screen.getByTestId("institution-row-inst_5c400001");
    expect(within(school).queryByTestId("institution-domains-missing")).toBeNull();
    expect(within(school).getByTestId("institution-domains")).toHaveTextContent("institutions.domainsNone");
  });

  it("AF-024: the domains field's example is neutral, never a guessed real domain", async () => {
    renderCard();
    const first = await screen.findByTestId("institution-row-a_sharqiyah");
    fireEvent.click(within(first).getByRole("button", { name: "institutions.actions.edit" }));
    const field = within(screen.getByTestId("institution-row-a_sharqiyah")).getByLabelText("institutions.fields.domains");
    expect(field).toHaveAttribute("placeholder", "example.edu");
    for (const lang of ["ar", "en", "fr"] as const) {
      const help = (locales[lang] as { institutions: { fields: { domainsHelp: string } } }).institutions.fields.domainsHelp;
      expect(help).toContain("example.edu");
      expect(help).not.toMatch(/\.om\b/);
    }
  });

  it("AF-024: shows each institution's e-mail domains and edits them", async () => {
    rows = [{ ...SHARQIYAH, email_domains: ["asu.edu.om"] }, SCHOOL];
    renderCard();
    const first = await screen.findByTestId("institution-row-a_sharqiyah");
    expect(within(first).getByTestId("institution-domains")).toHaveTextContent("institutions.domainsList");
    expect(within(screen.getByTestId("institution-row-inst_5c400001")).getByTestId("institution-domains")).toHaveTextContent(
      "institutions.domainsNone",
    );
    fireEvent.click(within(first).getByRole("button", { name: "institutions.actions.edit" }));
    const editing = screen.getByTestId("institution-row-a_sharqiyah");
    const box = within(editing).getByLabelText("institutions.fields.domains");
    expect(box).toHaveValue("asu.edu.om");
    expect(box).toHaveAttribute("dir", "ltr");
    fireEvent.change(box, { target: { value: ["ASU.edu.om", "student.asu.edu.om, asu.edu.om"].join("\n") } });
    fireEvent.click(within(editing).getByRole("button", { name: "institutions.actions.save" }));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("admin/institutions/a_sharqiyah", {
        name_ar: "جامعة الشرقية",
        name_en: "A'Sharqiyah University",
        kind: "university",
        email_domains: ["asu.edu.om", "student.asu.edu.om"],
      }),
    );
  });

  it("AF-024: refuses a domain with @ or * without calling the API, and shows the server's refusal", async () => {
    renderCard();
    const first = await screen.findByTestId("institution-row-a_sharqiyah");
    fireEvent.click(within(first).getByRole("button", { name: "institutions.actions.edit" }));
    const editing = screen.getByTestId("institution-row-a_sharqiyah");
    for (const bad of ["@asu.edu.om", "*.asu.edu.om", "asu"]) {
      fireEvent.change(within(editing).getByLabelText("institutions.fields.domains"), { target: { value: bad } });
      fireEvent.click(within(editing).getByRole("button", { name: "institutions.actions.save" }));
      expect(await screen.findByRole("alert")).toHaveTextContent("institutions.errors.invalid_domain");
    }
    expect(put).not.toHaveBeenCalled();
    fireEvent.change(within(editing).getByLabelText("institutions.fields.domains"), { target: { value: "asu.edu.om" } });
    failNext = { status: 400, error: "too_many_domains" };
    fireEvent.click(within(editing).getByRole("button", { name: "institutions.actions.save" }));
    await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent("institutions.errors.too_many_domains"));
  });

  it("deletes after a confirmation", async () => {
    renderCard();
    const second = await screen.findByTestId("institution-row-inst_5c400001");
    fireEvent.click(within(second).getByRole("button", { name: "institutions.actions.delete" }));
    expect(del).not.toHaveBeenCalled();
    fireEvent.click(within(second).getByRole("button", { name: "institutions.actions.confirmDelete" }));
    await waitFor(() => expect(del).toHaveBeenCalledWith("admin/institutions/inst_5c400001"));
    await waitFor(() => expect(screen.queryByTestId("institution-row-inst_5c400001")).toBeNull());
    expect(screen.getByRole("status")).toHaveTextContent("institutions.messages.deleted");
  });

  it("shows the in-use refusal when a delete races a new user", async () => {
    renderCard();
    const second = await screen.findByTestId("institution-row-inst_5c400001");
    fireEvent.click(within(second).getByRole("button", { name: "institutions.actions.delete" }));
    failNext = { status: 409, error: "institution_in_use" };
    fireEvent.click(within(second).getByRole("button", { name: "institutions.actions.confirmDelete" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("institutions.errors.institution_in_use");
  });
});
