// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-020: the profile details form (step and profile page) with the Oman rules.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { useState } from "react";

let maleOpen: boolean | null = false;
vi.mock("../../lib/publicConfig", () => ({
  usePublicConfig: () =>
    maleOpen === null
      ? null
      : {
          google_client_id: null,
          password_login: "staff_only",
          password_registration: false,
          male_registration_open: maleOpen,
        },
  clearPublicConfigCache: () => {},
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
}));
vi.mock("../../lib/api", () => ({ api: { get: vi.fn() }, userFacingApiError: () => "error" }));

// AF-023: the public institutions list, as `usePublicInstitutions` answers it.
const SHARQIYAH: Institution = {
  code: "a_sharqiyah",
  name_ar: "جامعة الشرقية",
  name_en: "A'Sharqiyah University",
  kind: "university",
  enabled: true,
};
let institutions: { data?: Institution[]; isError?: boolean } = { data: [SHARQIYAH] };
const includeAsked: (string | null | undefined)[] = [];
vi.mock("../../data/institutions", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../../data/institutions")>();
  return {
    ...actual,
    usePublicInstitutions: (include?: string | null) => {
      includeAsked.push(include);
      return { data: institutions.data, isError: institutions.isError ?? false };
    },
  };
});

import type { Institution } from "../../data/institutions";
import { ProfileDetailsForm, useProfileDetailsValidation } from "./ProfileDetailsForm";
import { profileDetailsFromUser, type ProfileDetailsValues } from "../../lib/profileDetails";
import type { User } from "../../types";

function makeUser(over: Partial<User> = {}): User {
  return {
    id: "u1",
    name: "مريم الحارثي",
    email: "s@example.com",
    role: "student",
    profile_completion_pending: true,
    gender: null,
    date_of_birth: null,
    country: null,
    birth_year: 2000,
    country_code: null,
    phone: null,
    spoken_languages: [],
    qiraat_taught: [],
    email_verified: true,
    preferred_language: "ar",
    has_password: false,
    timezone: null,
    first_name: null,
    second_name: null,
    third_name: null,
    tribe_name: null,
    full_name: "مريم الحارثي",
    name_parts_pending: false,
    university_code: null,
    ...over,
  };
}

/** The form with its own state; `latest` holds the values after each change. */
let latest: ProfileDetailsValues;
function Harness({ user, errors = {} }: { user: User; errors?: Record<string, string> }) {
  const [values, setValues] = useState(() => profileDetailsFromUser(user));
  function onChange(next: ProfileDetailsValues) {
    latest = next;
    setValues(next);
  }
  return <ProfileDetailsForm user={user} fieldErrors={errors} values={values} onChange={onChange} />;
}

function validation(user: User, values: ProfileDetailsValues) {
  return renderHook(() => useProfileDetailsValidation(user, values)).result.current;
}

describe("ProfileDetailsForm phone example (AF-020)", () => {
  it("shows the Omani 8-digit example, not the Saudi one", () => {
    render(<Harness user={makeUser()} />);
    const input = document.querySelector('input[name="phone"]') as HTMLInputElement;
    expect(input.placeholder).toBe("91234567");
    expect(input.maxLength).toBe(8);
    expect(screen.getByText("+968")).toBeInTheDocument();
  });
});

describe("ProfileDetailsForm gender (male switch)", () => {
  beforeEach(() => {
    maleOpen = false;
  });

  it("switch off: gender fixed to female with the female-only note, female is sent", () => {
    const user = makeUser();
    render(<Harness user={user} />);
    expect(screen.getByTestId("profile-gender")).toHaveAttribute("data-gender-mode", "fixedFemale");
    expect(screen.getByTestId("profile-gender-fixed")).toHaveTextContent("profile.female");
    expect(screen.getByTestId("profile-female-only-note")).toHaveTextContent("profile.oman.femaleOnlyNote");
    expect(screen.queryByRole("button", { name: "profile.male" })).toBeNull();

    const v = validation(user, { ...profileDetailsFromUser(user), phoneLocal: "91234567" });
    expect(v.validate()).toEqual({});
    expect(v.payload().gender).toBe("female");
  });

  it("switch off while the config loads: still fixed to female", () => {
    maleOpen = null;
    render(<Harness user={makeUser()} />);
    expect(screen.getByTestId("profile-gender")).toHaveAttribute("data-gender-mode", "fixedFemale");
  });

  it("switch on: the male/female choice comes back, no note", () => {
    maleOpen = true;
    const user = makeUser();
    render(<Harness user={user} />);
    expect(screen.queryByTestId("profile-female-only-note")).toBeNull();
    expect(screen.queryByTestId("profile-gender-fixed")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "profile.male" }));
    expect(latest.gender).toBe("male");

    // Nothing chosen yet: required.
    const empty = validation(user, { ...profileDetailsFromUser(user), phoneLocal: "91234567" });
    expect(empty.validate().gender).toBe("profile.errRequired");
    const chosen = validation(user, { ...latest, phoneLocal: "91234567" });
    expect(chosen.payload().gender).toBe("male");
  });

  it("switch off, existing male account: male shown read-only and sent unchanged", () => {
    const user = makeUser({ gender: "male" });
    render(<Harness user={user} />);
    expect(screen.getByTestId("profile-gender-fixed")).toHaveTextContent("profile.male");
    expect(screen.queryByTestId("profile-female-only-note")).toBeNull();
    const v = validation(user, { ...profileDetailsFromUser(user), phoneLocal: "91234567" });
    expect(v.payload().gender).toBe("male");
  });

  it("admins keep the choice while the switch is off", () => {
    render(<Harness user={makeUser({ role: "admin" })} />);
    expect(screen.getByTestId("profile-gender")).toHaveAttribute("data-gender-mode", "choice");
    expect(screen.getByRole("button", { name: "profile.male" })).toBeInTheDocument();
  });
});

describe("ProfileDetailsForm country, phone, languages, university", () => {
  beforeEach(() => {
    maleOpen = false;
  });

  it("shows Oman and +968 read-only and keeps only 8 digits in the phone field", () => {
    render(<Harness user={makeUser({ country: "SA", phone: "+966512345678" })} />);
    const country = document.getElementById("profile-country") as HTMLInputElement;
    expect(country.readOnly).toBe(true);
    expect(country.value).toMatch(/عُمان|عمان|Oman/);
    expect(screen.getByText("+968")).toBeInTheDocument();
    // A stored non-Omani phone is not shown.
    const phone = document.getElementById("profile-phone") as HTMLInputElement;
    expect(phone.value).toBe("");
    fireEvent.change(phone, { target: { value: "9a1 23-4567 89" } });
    expect(latest.phoneLocal).toBe("91234567");
  });

  it("validates the Omani mobile number", () => {
    const user = makeUser();
    const base = profileDetailsFromUser(user);
    expect(validation(user, { ...base, phoneLocal: "" }).validate().phone).toBe("profile.errRequired");
    for (const bad of ["21234567", "8123456", "81234567", "1234567"]) {
      expect(validation(user, { ...base, phoneLocal: bad }).validate().phone, bad).toBe("profile.oman.errPhone");
    }
    for (const good of ["91234567", "71234567"]) {
      expect(validation(user, { ...base, phoneLocal: good }).validate().phone, good).toBeUndefined();
    }
    const v = validation(user, { ...base, phoneLocal: "71234567" });
    expect(v.payload()).toMatchObject({ country: "OM", phone: "+96871234567" });
  });

  it("pre-fills a stored Omani number", () => {
    const values = profileDetailsFromUser(makeUser({ phone: "+968 9123 4567" }));
    expect(values.phoneLocal).toBe("91234567");
  });

  it("languages are optional and marked so; the offered list is ar, en, sw, bal", () => {
    const user = makeUser();
    render(<Harness user={user} />);
    expect(screen.getByText("profile.oman.optional")).toBeInTheDocument();
    for (const code of ["ar", "en", "sw", "bal"]) {
      expect(screen.getByRole("button", { name: `profile.lang.${code}` })).toBeInTheDocument();
    }
    for (const code of ["fr", "id", "ru"]) {
      expect(screen.queryByRole("button", { name: `profile.lang.${code}` })).toBeNull();
    }
    const v = validation(user, { ...profileDetailsFromUser(user), phoneLocal: "91234567" });
    expect(v.validate().languages).toBeUndefined();
    expect(v.payload().spoken_languages).toEqual([]);
  });

  it("drops the old language codes on save", () => {
    const user = makeUser({ spoken_languages: ["fr", "ar", "ru", "id", "bal"] });
    const values = profileDetailsFromUser(user);
    expect(values.spokenLanguages).toEqual(["ar", "bal"]);
    const v = validation(user, { ...values, phoneLocal: "91234567" });
    expect(v.payload().spoken_languages).toEqual(["ar", "bal"]);
  });

  it("shows the university read-only with the notice and sends its code", () => {
    institutions = { data: [SHARQIYAH] };
    const user = makeUser();
    render(<Harness user={user} />);
    const uni = document.getElementById("profile-university") as HTMLInputElement;
    expect(uni.readOnly).toBe(true);
    expect(uni.value).toBe("جامعة الشرقية");
    expect(screen.getByTestId("profile-university-notice")).toHaveTextContent("profile.oman.universityNotice");
    const v = validation(user, { ...profileDetailsFromUser(user), phoneLocal: "91234567" });
    expect(v.payload().university_code).toBe("a_sharqiyah");
  });

  it("selecting a language toggles it", () => {
    render(<Harness user={makeUser()} />);
    act(() => {
      fireEvent.click(screen.getByRole("button", { name: "profile.lang.sw" }));
    });
    expect(latest.spokenLanguages).toEqual(["sw"]);
  });
});

describe("ProfileDetailsForm institutions (AF-023)", () => {
  const COLLEGE: Institution = { code: "inst_c0110001", name_ar: "كلية البيان", name_en: null, kind: "college", enabled: true };
  const SCHOOL: Institution = { code: "inst_5c400001", name_ar: "مدرسة الأمل", name_en: "Al Amal School", kind: "school", enabled: true };
  const NIZWA: Institution = { code: "inst_0012a0a0", name_ar: "جامعة نزوى", name_en: null, kind: "university", enabled: true };
  const phone = { phoneLocal: "91234567" };

  beforeEach(() => {
    maleOpen = false;
    institutions = { data: [SHARQIYAH] };
    includeAsked.length = 0;
  });

  it("one institution: read-only (a college: جهة الدراسة), sent when nothing is stored", () => {
    institutions = { data: [{ ...COLLEGE }] };
    const user = makeUser();
    render(<Harness user={user} />);
    const field = document.getElementById("profile-university") as HTMLInputElement;
    expect(field.tagName).toBe("INPUT");
    expect(field.readOnly).toBe(true);
    expect(field.value).toBe("كلية البيان");
    expect(screen.getByText("institutions.form.label")).toBeInTheDocument();
    expect(screen.getByTestId("profile-university-notice")).toBeInTheDocument();
    const v = validation(user, { ...profileDetailsFromUser(user), ...phone });
    expect(v.ready).toBe(true);
    expect(v.validate().university).toBeUndefined();
    expect(v.payload().university_code).toBe(COLLEGE.code);
  });

  it("several: a select grouped by kind with a placeholder; the chosen one is sent", () => {
    institutions = { data: [SHARQIYAH, NIZWA, COLLEGE, SCHOOL] };
    const user = makeUser();
    render(<Harness user={user} />);
    const select = document.getElementById("profile-university") as HTMLSelectElement;
    expect(select.tagName).toBe("SELECT");
    expect(select.value).toBe("");
    expect(screen.getByRole("option", { name: "institutions.form.placeholder" })).toBeInTheDocument();
    const groups = Array.from(select.querySelectorAll("optgroup")).map((g) => g.label);
    expect(groups).toEqual(["institutions.group.university", "institutions.group.college", "institutions.group.school"]);
    expect(Array.from(select.querySelectorAll("optgroup")[0]!.querySelectorAll("option")).map((o) => o.value)).toEqual([
      "a_sharqiyah",
      NIZWA.code,
    ]);
    expect(screen.getByText("institutions.form.label")).toBeInTheDocument();
    expect(screen.getByTestId("profile-university-notice")).toBeInTheDocument();

    // Nothing chosen: required.
    const empty = validation(user, { ...profileDetailsFromUser(user), ...phone });
    expect(empty.validate().university).toBe("institutions.form.errRequired");
    expect(empty.payload().university_code).toBe("");

    fireEvent.change(select, { target: { value: SCHOOL.code } });
    expect(latest.universityCode).toBe(SCHOOL.code);
    const chosen = validation(user, { ...latest, ...phone });
    expect(chosen.validate()).toEqual({});
    expect(chosen.payload().university_code).toBe(SCHOOL.code);
  });

  it("several universities only: still labelled الجامعة, one group", () => {
    institutions = { data: [SHARQIYAH, NIZWA] };
    render(<Harness user={makeUser({ university_code: "a_sharqiyah" })} />);
    const select = document.getElementById("profile-university") as HTMLSelectElement;
    expect(select.value).toBe("a_sharqiyah");
    expect(select.querySelectorAll("optgroup")).toHaveLength(1);
    expect(screen.queryByRole("option", { name: "institutions.form.placeholder" })).toBeNull();
    expect(screen.getByText("profile.oman.university")).toBeInTheDocument();
  });

  it("a stored, now disabled, institution is asked for, shown as the current value and sent", () => {
    const old: Institution = { code: "inst_01d00001", name_ar: "كلية قديمة", name_en: null, kind: "college", enabled: false };
    institutions = { data: [SHARQIYAH, old] };
    const user = makeUser({ university_code: old.code });
    render(<Harness user={user} />);
    expect(includeAsked).toContain(old.code);
    const select = document.getElementById("profile-university") as HTMLSelectElement;
    expect(select.value).toBe(old.code);
    expect(screen.getByRole("option", { name: "كلية قديمة" })).toBeInTheDocument();
    const v = validation(user, { ...profileDetailsFromUser(user), ...phone });
    expect(v.payload().university_code).toBe(old.code);
  });

  it("a stored code missing from the list is still offered, labelled by its code", () => {
    institutions = { data: [SHARQIYAH] };
    render(<Harness user={makeUser({ university_code: "inst_90e00001" })} />);
    const select = document.getElementById("profile-university") as HTMLSelectElement;
    expect(select.value).toBe("inst_90e00001");
    expect(screen.getByRole("option", { name: "profile.universities.inst_90e00001" })).toBeInTheDocument();
  });

  it("while the list loads, saving waits", () => {
    institutions = {};
    const user = makeUser();
    render(<Harness user={user} />);
    const field = document.getElementById("profile-university") as HTMLInputElement;
    expect(field.readOnly).toBe(true);
    expect(field.value).toBe("institutions.form.loading");
    expect(screen.getByTestId("profile-university")).toHaveAttribute("data-university-status", "loading");
    const v = validation(user, { ...profileDetailsFromUser(user), ...phone });
    expect(v.ready).toBe(false);
    expect(v.validate()).toEqual({ form: "institutions.form.loading" });
  });

  it("when the list fails, falls back to AF-020: read-only default or the stored code", () => {
    institutions = { isError: true };
    const user = makeUser();
    render(<Harness user={user} />);
    const field = document.getElementById("profile-university") as HTMLInputElement;
    expect(field.readOnly).toBe(true);
    expect(field.value).toBe("profile.universities.a_sharqiyah");
    const v = validation(user, { ...profileDetailsFromUser(user), ...phone });
    expect(v.ready).toBe(true);
    expect(v.validate()).toEqual({});
    expect(v.payload().university_code).toBe("a_sharqiyah");

    const stored = makeUser({ university_code: "inst_5a5a5a5a" });
    const kept = validation(stored, { ...profileDetailsFromUser(stored), ...phone });
    expect(kept.payload().university_code).toBe("inst_5a5a5a5a");
  });
});

describe("ProfileDetailsForm qiraat (AF-065)", () => {
  beforeEach(() => {
    maleOpen = false;
    institutions = { data: [SHARQIYAH] };
  });
  const filled = (user: User): ProfileDetailsValues => ({ ...profileDetailsFromUser(user), phoneLocal: "91234567" });

  it("a مشرفة المنصة who teaches no group sees the field, optional, and what she chooses is sent", () => {
    const user = makeUser({ role: "platform_staff", qiraat_required: false });
    render(<Harness user={user} />);
    const legend = screen.getByText(/profile\.qiraat\.title/);
    expect(legend).toHaveTextContent("profile.oman.optional");
    const v = validation(user, filled(user));
    expect(v.validate()).toEqual({});
    expect(v.payload().qiraat_taught).toEqual([]);
    const chosen = validation(user, { ...filled(user), qiraatTaught: ["hafs_asim"] });
    expect(chosen.payload().qiraat_taught).toEqual(["hafs_asim"]);
  });

  it("is required of her once she teaches a group", () => {
    const user = makeUser({ role: "platform_staff", qiraat_required: true });
    render(<Harness user={user} />);
    expect(screen.getByText(/profile\.qiraat\.title/)).not.toHaveTextContent("profile.oman.optional");
    expect(validation(user, filled(user)).validate()).toEqual({ qiraat: "profile.errQiraat" });
  });

  it("stays required of an أميرة and a مشرفة الأميرات; the admin is not asked", () => {
    for (const role of ["teacher", "supervisor"] as const) {
      const user = makeUser({ role });
      expect(validation(user, filled(user)).validate()).toEqual({ qiraat: "profile.errQiraat" });
    }
    const admin = makeUser({ role: "admin", gender: "female" });
    render(<Harness user={admin} />);
    expect(screen.queryByText(/profile\.qiraat\.title/)).toBeNull();
    expect(validation(admin, filled(admin)).validate()).toEqual({});
  });
});
