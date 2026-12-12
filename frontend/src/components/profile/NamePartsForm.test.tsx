// SPDX-License-Identifier: AGPL-3.0-or-later

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";

// `request` records the calls; `reply` answers them (a plain function, so a
// rejected reply is only ever seen by the form).
const request = vi.fn();
let reply: () => Promise<unknown> = async () => ({});
vi.mock("../../lib/api", () => ({
  api: {
    request: (...args: unknown[]) => {
      request(...args);
      return reply();
    },
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { NamePartsForm } from "./NamePartsForm";
import { splitSingleName } from "../../lib/personName";

const savedUser = {
  id: "u1",
  name: "محمد الحارثي",
  email: "s@example.com",
  role: "student",
  profile_completion_pending: false,
  first_name: "محمد",
  second_name: "سالم",
  third_name: "علي",
  tribe_name: "الحارثي",
  full_name: "محمد سالم علي الحارثي",
  name_parts_pending: false,
};

function field(name: string): HTMLInputElement {
  return document.querySelector(`input[name="${name}"]`) as HTMLInputElement;
}

describe("NamePartsForm", () => {
  beforeEach(() => {
    request.mockReset();
    reply = async () => ({});
  });

  it("tells the user the name goes on the certificate", () => {
    render(<NamePartsForm initialValues={splitSingleName("")} submitLabel="save" onSaved={vi.fn()} />);
    expect(screen.getByTestId("name-parts-certificate-note")).toHaveTextContent("nameParts.certificateNote");
  });

  it("shows the errors and sends nothing while a part is refused", async () => {
    const onSaved = vi.fn();
    render(
      <NamePartsForm initialValues={splitSingleName("محمد الحارثي")} submitLabel="save" onSaved={onSaved} />,
    );
    // Pre-filled from the Google name: first and tribe.
    expect(field("first_name").value).toBe("محمد");
    expect(field("tribe_name").value).toBe("الحارثي");
    fireEvent.change(field("third_name"), { target: { value: "علي1" } });
    fireEvent.click(screen.getByRole("button", { name: "save" }));
    expect(await screen.findByText("nameParts.errRequired")).toBeInTheDocument();
    expect(screen.getByText("nameParts.errInvalid")).toBeInTheDocument();
    expect(request).not.toHaveBeenCalled();
    expect(onSaved).not.toHaveBeenCalled();
  });

  it("sends the normalized parts and reports the saved user", async () => {
    reply = async () => ({ data: savedUser });
    const onSaved = vi.fn();
    render(
      <NamePartsForm initialValues={splitSingleName("محمد الحارثي")} submitLabel="save" onSaved={onSaved} />,
    );
    fireEvent.change(field("second_name"), { target: { value: "  سالم " } });
    fireEvent.change(field("third_name"), { target: { value: "علي" } });
    expect(screen.getByTestId("name-parts-full")).toHaveTextContent("محمد سالم علي الحارثي");
    expect(screen.getByTestId("name-parts-short")).toHaveTextContent("محمد الحارثي");
    fireEvent.click(screen.getByRole("button", { name: "save" }));
    await waitFor(() => expect(onSaved).toHaveBeenCalled());
    expect(request).toHaveBeenCalledWith({
      method: "put",
      url: "profile/name",
      data: { first_name: "محمد", second_name: "سالم", third_name: "علي", tribe_name: "الحارثي" },
    });
    expect(onSaved.mock.calls[0]![0]).toMatchObject({ name_parts_pending: false, full_name: "محمد سالم علي الحارثي" });
  });

  it("shows a refused field from the server next to its input", async () => {
    // What axios rejects with for `400 {"error": ..., "field": ...}`.
    const refused = {
      isAxiosError: true,
      response: { status: 400, data: { error: "name_part_too_long", field: "tribe_name" } },
    };
    reply = () => Promise.reject(refused);
    render(
      <NamePartsForm
        initialValues={{ first_name: "محمد", second_name: "سالم", third_name: "علي", tribe_name: "الحارثي" }}
        submitLabel="save"
        onSaved={() => {}}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "save" }));
    expect(await screen.findByText("nameParts.errTooLong")).toBeInTheDocument();
  });
});
