// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-069: Arabic digits in number fields, typed or pasted.

import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { useState } from "react";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { acceptArabicDigits, toLatinDigits } from "./arabicDigits";

function Fields() {
  const [seats, setSeats] = useState("");
  const [phone, setPhone] = useState("");
  const [year, setYear] = useState("");
  const [name, setName] = useState("");
  return (
    <>
      <input aria-label="seats" type="number" value={seats} onChange={(e) => setSeats(e.target.value)} />
      <input aria-label="phone" type="tel" maxLength={8} value={phone} onChange={(e) => setPhone(e.target.value.replace(/\D/g, ""))} />
      <input aria-label="year" inputMode="numeric" value={year} onChange={(e) => setYear(e.target.value.replace(/\D/g, ""))} />
      <input aria-label="name" value={name} onChange={(e) => setName(e.target.value)} />
    </>
  );
}

let undo = () => {};
beforeEach(() => {
  undo = acceptArabicDigits();
});
afterEach(() => undo());

describe("Arabic digits in number fields (AF-069)", () => {
  it("toLatinDigits: Arabic-Indic, Persian and the decimal mark; nothing else", () => {
    expect(toLatinDigits("٢٠")).toBe("20");
    expect(toLatinDigits("۴۵")).toBe("45");
    expect(toLatinDigits("٧٥٫٥")).toBe("75.5");
    expect(toLatinDigits("حلقة 3")).toBe("حلقة 3");
  });

  it("«٢٠» typed in a number field is 20, in a phone or year field its digits stay", async () => {
    const user = userEvent.setup();
    render(<Fields />);
    await user.type(screen.getByLabelText("seats"), "٢٠");
    expect(screen.getByLabelText("seats")).toHaveValue(20);
    await user.type(screen.getByLabelText("phone"), "٩١٢٣٤٥٦٧");
    expect(screen.getByLabelText("phone")).toHaveValue("91234567");
    await user.type(screen.getByLabelText("year"), "١٤٤٨");
    expect(screen.getByLabelText("year")).toHaveValue("1448");
  });

  it("a paste is changed too, 0-9 still work, and a name keeps what is typed", async () => {
    const user = userEvent.setup();
    render(<Fields />);
    await user.click(screen.getByLabelText("seats"));
    await user.paste("١٥");
    expect(screen.getByLabelText("seats")).toHaveValue(15);
    await user.type(screen.getByLabelText("seats"), "0");
    expect(screen.getByLabelText("seats")).toHaveValue(150);
    await user.type(screen.getByLabelText("name"), "حلقة ٣");
    expect(screen.getByLabelText("name")).toHaveValue("حلقة ٣");
  });
});
