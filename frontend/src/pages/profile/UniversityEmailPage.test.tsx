// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024: the university e-mail step of sign-up, in Arabic: the address with
// the domain hint, the code, the resend timer and the server's refusals.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { AxiosError, AxiosHeaders } from "axios";

import type { UniversityEmailStatus } from "../../data/universityEmail";
import type { User } from "../../types";

function refusal(status: number, data: Record<string, unknown>): AxiosError {
  const headers = new AxiosHeaders();
  return new AxiosError("fail", "ERR", undefined, undefined, {
    status,
    statusText: "",
    headers,
    config: { headers },
    data,
  });
}

const DOMAIN = "utas.edu.om";

function baseStatus(over: Partial<UniversityEmailStatus> = {}): UniversityEmailStatus {
  return {
    required: true,
    check_enabled: true,
    applies: true,
    institution: { code: "utas_ibra", name_ar: "جامعة التقنية والعلوم التطبيقية بإبراء", name_en: null },
    domains: [DOMAIN],
    email: null,
    verified: false,
    verified_at: null,
    verified_by_admin: false,
    pending: null,
    resend_at: null,
    codes_left_today: 5,
    code_ttl_minutes: 10,
    resend_after_seconds: 60,
    ...over,
  };
}

let status: UniversityEmailStatus = baseStatus();
let codeAnswer: (email: string) => UniversityEmailStatus | AxiosError = () => baseStatus();
let verifyAnswer: (code: string) => Partial<User> | AxiosError = () => ({});

const INSTITUTIONS = [
  { code: "utas_ibra", name_ar: "جامعة التقنية والعلوم التطبيقية بإبراء", name_en: null, kind: "university", enabled: true },
  { code: "chs_ibra", name_ar: "كلية العلوم الصحية إبراء", name_en: null, kind: "college", enabled: true },
];
const get = vi.fn(async (url: string) => (url === "institutions" ? { data: INSTITUTIONS } : { data: status }));
const request = vi.fn(async (opts: { data: Record<string, unknown> }) => ({
  data: { ...student, university_code: opts.data.university_code, university_email_required: false },
}));
const post = vi.fn(async (url: string, body: { email?: string; code?: string }) => {
  if (url === "me/university-email/code") {
    const answer = codeAnswer(body.email ?? "");
    if (answer instanceof AxiosError) throw answer;
    status = answer;
    return { data: answer };
  }
  const answer = verifyAnswer(body.code ?? "");
  if (answer instanceof AxiosError) throw answer;
  return { data: { ...student, ...answer } };
});

vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    post: (url: string, body: { email?: string; code?: string }) => post(url, body),
    request: (opts: { data: Record<string, unknown> }) => request(opts),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("../../components/ui/LanguageSwitcher", () => ({ LanguageSwitcher: () => null }));

import i18n from "../../i18n";
import ar from "../../i18n/locales/ar.json";
import { useAuthStore } from "../../stores/authStore";
import { UniversityEmailPage } from "./UniversityEmailPage";

const student: User = {
  id: "u1",
  name: "مريم الحارثي",
  email: "maryam@gmail.com",
  role: "student",
  profile_completion_pending: false,
  gender: "female",
  date_of_birth: null,
  country: "OM",
  birth_year: 2004,
  country_code: "OM",
  phone: "+96891234567",
  spoken_languages: [],
  qiraat_taught: [],
  email_verified: true,
  preferred_language: "ar",
  has_password: false,
  timezone: null,
  first_name: "مريم",
  second_name: "سالم",
  third_name: "علي",
  tribe_name: "الحارثي",
  full_name: "مريم سالم علي الحارثي",
  name_parts_pending: false,
  university_code: "utas_ibra",
  university_email_required: true,
};

const t = ar.universityEmail;

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/profile/university-email"]}>
        <Routes>
          <Route path="/profile/university-email" element={<UniversityEmailPage />} />
          <Route path="/" element={<p>app home</p>} />
          <Route path="/j/:code" element={<p>join page</p>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

function pendingStatus(email: string): UniversityEmailStatus {
  return baseStatus({
    email,
    pending: { email, expires_at: new Date(Date.now() + 600_000).toISOString(), attempts_left: 5 },
    resend_at: new Date(Date.now() + 60_000).toISOString(),
    codes_left_today: 4,
  });
}

describe("UniversityEmailPage", () => {
  beforeEach(async () => {
    await i18n.changeLanguage("ar");
    status = baseStatus();
    codeAnswer = (email) => pendingStatus(email);
    verifyAnswer = () => ({ university_email_required: false, university_email: "s1@utas.edu.om" });
    get.mockClear();
    post.mockClear();
    request.mockClear();
    useAuthStore.setState({ user: { ...student } });
  });
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("renders the step in Arabic with the domain hint", async () => {
    renderPage();
    expect(screen.getByText(t.title)).toBeInTheDocument();
    expect(screen.getByText(t.subtitle)).toBeInTheDocument();
    const hint = await screen.findByTestId("university-email-hint");
    expect(hint.textContent).toContain(`@${DOMAIN}`);
    expect(hint.textContent).toContain("يجب أن ينتهي البريد بـ");
    expect(screen.getByTestId("university-email-institution")).toHaveTextContent("جامعة التقنية والعلوم التطبيقية بإبراء");
    const input = screen.getByLabelText(t.emailLabel);
    expect(input).toHaveAttribute("dir", "ltr");
    expect(input).toHaveAttribute("placeholder", `name@${DOMAIN}`);
    expect(document.documentElement.dir).toBe("rtl");
    expect(screen.getByRole("button", { name: t.send })).toBeInTheDocument();
  });

  it("sends the code, shows the code field and counts down before a new code", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"] });
    vi.setSystemTime(new Date("2026-12-13T10:00:00Z"));
    renderPage();
    const input = await screen.findByLabelText(t.emailLabel);
    await waitFor(() => expect(screen.getByRole("button", { name: t.send })).toBeEnabled());
    fireEvent.change(input, { target: { value: "s1@utas.edu.om" } });
    fireEvent.click(screen.getByRole("button", { name: t.send }));

    const code = await screen.findByLabelText(t.codeLabel);
    expect(post).toHaveBeenCalledWith("me/university-email/code", { email: "s1@utas.edu.om" });
    expect(screen.getByTestId("university-email-sent").textContent).toContain("s1@utas.edu.om");
    expect(code).toHaveAttribute("inputmode", "numeric");
    expect(code).toHaveAttribute("autocomplete", "one-time-code");
    const resend = screen.getByTestId("university-email-resend");
    expect(resend).toBeDisabled();
    expect(resend).toHaveTextContent("إعادة الإرسال بعد 60 ثانية");

    act(() => {
      vi.advanceTimersByTime(30_000);
    });
    expect(screen.getByTestId("university-email-resend")).toHaveTextContent("إعادة الإرسال بعد 30 ثانية");
    act(() => {
      vi.advanceTimersByTime(30_000);
    });
    expect(screen.getByTestId("university-email-resend")).toBeEnabled();
    expect(screen.getByTestId("university-email-resend")).toHaveTextContent(t.resend);
  });

  it("shows the server's refusals in Arabic", async () => {
    codeAnswer = () => refusal(400, { error: "wrong_domain", code: "wrong_domain" });
    renderPage();
    const input = await screen.findByLabelText(t.emailLabel);
    await waitFor(() => expect(screen.getByRole("button", { name: t.send })).toBeEnabled());
    fireEvent.change(input, { target: { value: "s1@gmail.com" } });
    fireEvent.click(screen.getByRole("button", { name: t.send }));
    expect(await screen.findByRole("alert")).toHaveTextContent(t.errors.wrong_domain);

    codeAnswer = () => refusal(429, { error: "daily_code_limit", code: "daily_code_limit" });
    fireEvent.click(screen.getByRole("button", { name: t.send }));
    await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent(t.errors.daily_code_limit));

    codeAnswer = () => refusal(409, { error: "email_taken", code: "email_taken" });
    fireEvent.click(screen.getByRole("button", { name: t.send }));
    await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent(t.errors.email_taken));
  });

  it("shows a wrong code with the attempts left, and too many attempts", async () => {
    status = pendingStatus("s1@utas.edu.om");
    verifyAnswer = () => refusal(400, { error: "code_wrong", code: "code_wrong", attempts_left: 3 });
    renderPage();
    const code = await screen.findByLabelText(t.codeLabel);
    // Arabic digits typed on an Arabic keyboard become ASCII.
    fireEvent.change(code, { target: { value: "١٢٣٤٥٦" } });
    expect(code).toHaveValue("123456");
    fireEvent.click(screen.getByRole("button", { name: t.confirm }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(t.errors.code_wrong);
    expect(alert).toHaveTextContent("محاولات متبقية: 3");
    expect(post).toHaveBeenLastCalledWith("me/university-email/verify", { code: "123456" });

    verifyAnswer = () => refusal(429, { error: "too_many_attempts", code: "too_many_attempts" });
    fireEvent.click(screen.getByRole("button", { name: t.confirm }));
    await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent(t.errors.too_many_attempts));

    verifyAnswer = () => refusal(400, { error: "code_expired", code: "code_expired" });
    fireEvent.click(screen.getByRole("button", { name: t.confirm }));
    await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent(t.errors.code_expired));

    // Fewer than six digits: refused here, nothing sent.
    post.mockClear();
    fireEvent.change(code, { target: { value: "12" } });
    fireEvent.click(screen.getByRole("button", { name: t.confirm }));
    await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent(t.errors.invalid_code));
    expect(post).not.toHaveBeenCalled();
  });

  it("opens the app once the code is right", async () => {
    status = pendingStatus("s1@utas.edu.om");
    renderPage();
    const code = await screen.findByLabelText(t.codeLabel);
    fireEvent.change(code, { target: { value: "042917" } });
    fireEvent.click(screen.getByRole("button", { name: t.confirm }));
    expect(await screen.findByText("app home")).toBeInTheDocument();
    expect(useAuthStore.getState().user?.university_email_required).toBe(false);
  });

  it("AF-030: goes on to the stashed join link once the code is right", async () => {
    sessionStorage.setItem("share_next", "/j/k7m2-p9xd");
    status = pendingStatus("s1@utas.edu.om");
    renderPage();
    const code = await screen.findByLabelText(t.codeLabel);
    fireEvent.change(code, { target: { value: "042917" } });
    fireEvent.click(screen.getByRole("button", { name: t.confirm }));
    expect(await screen.findByText("join page")).toBeInTheDocument();
    expect(screen.queryByText("app home")).toBeNull();
  });

  it("lets her change a wrongly chosen place of study (the profile page is behind the same gate)", async () => {
    renderPage();
    fireEvent.click(await screen.findByTestId("change-institution"));
    const select = await screen.findByLabelText(t.institutionLabel);
    await waitFor(() => expect(screen.getByRole("option", { name: "كلية العلوم الصحية إبراء" })).toBeInTheDocument());
    fireEvent.change(select, { target: { value: "chs_ibra" } });
    fireEvent.click(screen.getByRole("button", { name: t.saveInstitution }));
    await waitFor(() => expect(request).toHaveBeenCalled());
    const sent = request.mock.calls[0]![0] as { method?: string; url?: string; data: Record<string, unknown> };
    expect(sent.data).toMatchObject({
      university_code: "chs_ibra",
      gender: "female",
      birth_year: 2004,
      country: "OM",
      phone: "+96891234567",
    });
    // That institution has no domains: the check is gone and the app opens.
    expect(await screen.findByText("app home")).toBeInTheDocument();
  });

  it("is not shown to someone the server does not ask", () => {
    useAuthStore.setState({ user: { ...student, university_email_required: false } });
    renderPage();
    expect(screen.getByText("app home")).toBeInTheDocument();
    expect(get).not.toHaveBeenCalled();
  });
});
