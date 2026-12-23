// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-026: when the floating support button shows. AF-049 (fix 1, F1): a page
// with its own bar stuck to the bottom of the screen (the set-up wizard's
// «السابق» / «التالي») leaves room for the button on the inline-end side
// (left in Arabic, right in English/French), so a tap on the bar's last button
// never lands on the support chat. The button itself does not move.

import { matchPath, useLocation } from "react-router-dom";
import { useSupportContact, type SupportContact } from "../../data/supportContact";

/** Routes where the button would cover controls (a live room, the demo room). */
export const SUPPORT_HIDDEN_ON = ["/sessions/:id/live", "/demo"];

export function supportButtonShownOn(pathname: string, contact: SupportContact | null | undefined): boolean {
  const hiddenHere = SUPPORT_HIDDEN_ON.some((pattern) => matchPath(pattern, pathname));
  return !hiddenHere && Boolean(contact?.whatsapp || contact?.email);
}

export function useSupportButtonShown(): boolean {
  const { pathname } = useLocation();
  const { data } = useSupportContact();
  return supportButtonShownOn(pathname, data);
}

/**
 * Padding on the inline-end side of a bar stuck to the bottom of the screen,
 * so its content ends before the support button. The button sits 1rem from
 * the screen's edge, is 3.5rem wide with a 4px ring (its far side 4.75rem from
 * the edge); the page content starts 1rem in and the bar reaches 0.25rem past
 * it, so 4.5rem from the bar's edge leaves a small gap. From `xl` the content
 * column is far from the screen's edge and the bar keeps its own padding.
 */
export const SUPPORT_BUTTON_CLEARANCE = "pe-[4.5rem] xl:pe-1";

export function supportClearanceClass(shown: boolean): string {
  return shown ? SUPPORT_BUTTON_CLEARANCE : "";
}

/**
 * AF-069: padding on both sides of a full-width button in the card of a
 * set-up page (the four-part name, the profile details). On a phone the card's content
 * starts 2.5rem from the screen's edge and the support button reaches 4.75rem, so it
 * covered part of «حفظ ومتابعة»; 2.75rem more clears it at any scroll position.
 * From `sm` the card is narrower than the screen and needs nothing.
 */
export const SUPPORT_CARD_CLEARANCE = "max-sm:px-11";
