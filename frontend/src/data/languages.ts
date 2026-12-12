// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { OFFERED_LANGUAGE_CODES, type OfferedLanguageCode } from "./profilePolicy";

/** AF-020: the spoken languages offered on the profile (see `profilePolicy.ts`). */
export const SPOKEN_LANGUAGE_CODES = OFFERED_LANGUAGE_CODES;

export type SpokenLanguageCode = OfferedLanguageCode;
