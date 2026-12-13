// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: «إدراج حقل» inserts the chosen `{{key}}` where the caret was in the
// text box, even though opening the menu moves the focus.

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { PropertiesPanel } from "./PropertiesPanel";
import { emptyDoc, newTextElement } from "../../../lib/certificates";
import type { BuilderAction } from "../../../lib/certificateBuilder";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));
vi.mock("../AuthedImage", () => ({ AuthedImage: () => null }));

function setup(text: string) {
  const doc = emptyDoc();
  const el = newTextElement(doc, text);
  const withEl = { ...doc, elements: [el] };
  const dispatch = vi.fn<(a: BuilderAction) => void>();
  render(
    <PropertiesPanel
      doc={withEl}
      selected={el}
      locked={false}
      warnings={[]}
      fonts={[]}
      dispatch={dispatch}
      teachersCanIssue={false}
      onTeachersCanIssue={() => {}}
      onPickBackground={() => {}}
      onChangeImage={() => {}}
    />,
  );
  return { el, dispatch };
}

describe("«إدراج حقل»", () => {
  it("inserts the placeholder at the caret", () => {
    const text = "تشهد منصة عفيفة بأن  أتمّت";
    const { el, dispatch } = setup(text);
    const area = screen.getByTestId("text-input") as HTMLTextAreaElement;
    const caret = text.indexOf("  ") + 1;
    area.focus();
    area.setSelectionRange(caret, caret);

    const button = screen.getByRole("button", { name: /certificates\.builder\.props\.insertField/ });
    fireEvent.pointerDown(button);
    // Opening the menu takes the focus away from the text box.
    button.focus();
    fireEvent.click(button);
    const menu = screen.getByRole("menu");
    // Each entry has the Arabic label and an example.
    const item = within(menu).getByRole("menuitem", { name: /certificates\.builder\.placeholders\.student_full_name/ });
    expect(item).toHaveTextContent("فاطمة بنت سالم بن حمد البوسعيدية");
    fireEvent.click(item);

    expect(dispatch).toHaveBeenCalledWith({
      type: "update",
      id: el.id,
      patch: { text: "تشهد منصة عفيفة بأن {{student_full_name}} أتمّت" },
      coalesce: undefined,
    });
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("replaces a selected word", () => {
    const { dispatch } = setup("الإنجاز: XXXX");
    const area = screen.getByTestId("text-input") as HTMLTextAreaElement;
    area.setSelectionRange(9, 13);
    const button = screen.getByRole("button", { name: /insertField/ });
    fireEvent.pointerDown(button);
    fireEvent.click(button);
    fireEvent.click(screen.getByRole("menuitem", { name: /placeholders\.achievement/ }));
    expect(dispatch.mock.calls[0]![0]).toMatchObject({ patch: { text: "الإنجاز: {{achievement}}" } });
  });

  it("shows the verse note under a verse block", () => {
    const doc = emptyDoc();
    const el = newTextElement(doc, "﴿ قُلْ هُوَ اللَّهُ أَحَدٌ ﴾");
    render(
      <PropertiesPanel
        doc={{ ...doc, elements: [el] }}
        selected={el}
        locked={false}
        warnings={[]}
        fonts={[]}
        dispatch={() => {}}
        teachersCanIssue={false}
        onTeachersCanIssue={() => {}}
        onPickBackground={() => {}}
        onChangeImage={() => {}}
      />,
    );
    expect(screen.getByTestId("verse-note")).toHaveTextContent("certificates.builder.props.verseNote");
  });
});
