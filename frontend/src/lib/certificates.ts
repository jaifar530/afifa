// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * AF-018: certificates. The template document mirrors the server's
 * `certificates/doc.rs` (plan section 3): millimetres, origin top-left, `x` is
 * the left edge of the element's box. The server validates with
 * `deny_unknown_fields`, so editor-only state (selection, lock) never goes
 * into the document.
 */

// ─── Document ────────────────────────────────────────────────────────────

export const CERTIFICATE_KINDS = ["completion", "memorization", "attendance", "appreciation"] as const;
export type CertificateKind = (typeof CERTIFICATE_KINDS)[number];

export const TEMPLATE_STATUSES = ["draft", "published", "archived"] as const;
export type TemplateStatus = (typeof TEMPLATE_STATUSES)[number];

export type Digits = "arabic_indic" | "latin";
export type BackgroundFit = "cover" | "contain" | "stretch";
export type TextAlign = "right" | "center" | "left";
export type TextDirection = "rtl" | "ltr";
export type ImageRole = "logo" | "signature" | "stamp" | "image";
export type ImageFit = "contain" | "stretch";

export interface PageBackground {
  asset_id: string;
  fit: BackgroundFit;
}

export interface PageSpec {
  width_mm: number;
  height_mm: number;
  background_color: string;
  /** Omitted when the page has no background image. */
  background?: PageBackground;
}

export interface TextElement {
  id: string;
  type: "text";
  x: number;
  y: number;
  w: number;
  h: number;
  text: string;
  font: string;
  weight: number;
  size_pt: number;
  min_size_pt: number;
  color: string;
  align: TextAlign;
  direction: TextDirection;
  line_height: number;
  max_lines: number;
  shrink: boolean;
  opacity: number;
}

export interface ImageElement {
  id: string;
  type: "image";
  role: ImageRole;
  asset_id: string;
  x: number;
  y: number;
  w: number;
  h: number;
  fit: ImageFit;
  opacity: number;
}

export interface QrElement {
  id: string;
  type: "qr";
  x: number;
  y: number;
  /** Side of the square in mm (at least {@link QR_MIN_MM}). */
  size: number;
  color: string;
  background: string;
}

export interface LineElement {
  id: string;
  type: "line";
  x: number;
  y: number;
  w: number;
  thickness: number;
  color: string;
}

export type CertificateElement = TextElement | ImageElement | QrElement | LineElement;
export type ElementType = CertificateElement["type"];

export interface CertificateDoc {
  v: 1;
  page: PageSpec;
  digits: Digits;
  elements: CertificateElement[];
}

// ─── Limits (plan section 3) ─────────────────────────────────────────────

/** Margin on each side of a new text block (a new block is page width minus 2 × 20 mm). */
export const MARGIN_MM = 20;
export const PAGE_MIN_MM = 100;
export const PAGE_MAX_MM = 600;
export const QR_MIN_MM = 18;
export const QR_DEFAULT_MM = 26;
export const MAX_ELEMENTS = 60;
export const TEXT_MAX_CHARS = 2000;
export const SIZE_PT_MIN = 6;
export const SIZE_PT_MAX = 200;
export const LINE_HEIGHT_MIN = 1;
export const LINE_HEIGHT_MAX = 3;
export const MAX_LINES_MAX = 12;
export const LINE_THICKNESS_MIN = 0.1;
export const LINE_THICKNESS_MAX = 5;
export const ACHIEVEMENT_MAX = 200;
export const GRADE_MAX = 40;
/** At most this many students per issue request (plan section 6). */
export const ISSUE_MAX_STUDENTS = 200;
/** Upload caps (plan section 5): a page background, any other image. */
export const BACKGROUND_MAX_BYTES = 12 * 1024 * 1024;
export const IMAGE_MAX_BYTES = 4 * 1024 * 1024;
export const IMAGE_MAX_PX = 6000;
/** 1 pt in mm. */
export const PT_MM = 25.4 / 72;

export const PAGE_PRESETS = {
  a4_landscape: { width_mm: 297, height_mm: 210 },
  a4_portrait: { width_mm: 210, height_mm: 297 },
  a5_landscape: { width_mm: 210, height_mm: 148 },
  a5_portrait: { width_mm: 148, height_mm: 210 },
  letter_landscape: { width_mm: 279.4, height_mm: 215.9 },
} as const;
export type PagePresetKey = keyof typeof PAGE_PRESETS;
export const PAGE_PRESET_KEYS = Object.keys(PAGE_PRESETS) as PagePresetKey[];

/** The preset matching the page size, or `custom`. */
export function pagePresetOf(page: Pick<PageSpec, "width_mm" | "height_mm">): PagePresetKey | "custom" {
  for (const key of PAGE_PRESET_KEYS) {
    const p = PAGE_PRESETS[key];
    if (Math.abs(p.width_mm - page.width_mm) < 0.05 && Math.abs(p.height_mm - page.height_mm) < 0.05) return key;
  }
  return "custom";
}

/** Recommended background size in pixels (300 dpi) for a page. */
export function recommendedBackgroundPx(page: Pick<PageSpec, "width_mm" | "height_mm">): { w: number; h: number } {
  const px = (mm: number) => Math.round((mm / 25.4) * 300);
  return { w: px(page.width_mm), h: px(page.height_mm) };
}

/** Brand colours offered next to the colour picker (HANDOVER section 12). */
export const BRAND_SWATCHES = [
  "#00399E",
  "#0A2463",
  "#6C81C4",
  "#8A6200",
  "#CD9303",
  "#1A1A1A",
  "#6B7280",
  "#FFFFFF",
] as const;

/** Families the renderer offers (plan 2.5); the real list comes from `GET /certificate-fonts`. */
export const FALLBACK_FONTS: { family: string; weights: number[] }[] = [
  { family: "Amiri", weights: [400, 700] },
  { family: "IBM Plex Sans Arabic", weights: [400, 600] },
  { family: "Noto Naskh Arabic", weights: [400, 700] },
  { family: "Cairo", weights: [400, 700] },
  { family: "Aref Ruqaa", weights: [400, 700] },
  { family: "Amiri Quran", weights: [400] },
];
export const DEFAULT_FONT = "Amiri";
/** Families recommended for verses (plan 2.5). */
export const VERSE_FONTS = ["Amiri", "Amiri Quran"];

// ─── Placeholders (plan section 4) ───────────────────────────────────────

export const PLACEHOLDER_KEYS = [
  "student_full_name",
  "student_short_name",
  "teacher_full_name",
  "teacher_name",
  "room_name",
  // AF-049 A5 (B3, `requires: "course"`): the series' مقرر, its سورة and year.
  "course_name",
  "course_surah",
  "academic_year",
  "achievement",
  "grade",
  "date_hijri",
  "date_gregorian",
  "date_gregorian_numeric",
  "serial",
  "verify_url",
] as const;
export type PlaceholderKey = (typeof PLACEHOLDER_KEYS)[number];

/** Placeholders that need a halaqah chosen when issuing. */
export const ROOM_PLACEHOLDERS: readonly PlaceholderKey[] = ["teacher_full_name", "teacher_name", "room_name"];
/**
 * AF-049 A5: the مقرر's fields. Like the room's they need a halaqah (the
 * server answers `room_required`, `reason: "template"`, without one); in a
 * free halaqah they print empty, and `course_surah` is empty for a مقرر with
 * no سورة.
 */
export const COURSE_PLACEHOLDERS: readonly PlaceholderKey[] = ["course_name", "course_surah", "academic_year"];
/** Placeholders that hold a person's name (shrink is on by default for these blocks). */
export const NAME_PLACEHOLDERS: readonly PlaceholderKey[] = [
  "student_full_name",
  "student_short_name",
  "teacher_full_name",
  "teacher_name",
];

export const SAMPLE_SERIAL = "AF-SAMPL-E0000";

/** Sample values the builder's preview uses (plan section 4); dates come from `lib/hijri`. */
export const PLACEHOLDER_SAMPLES: Record<Exclude<PlaceholderKey, "date_hijri" | "date_gregorian" | "date_gregorian_numeric">, string> = {
  student_full_name: "فاطمة بنت سالم بن حمد البوسعيدية",
  student_short_name: "فاطمة البوسعيدية",
  teacher_full_name: "نورة بنت سيف الحارثية",
  teacher_name: "نورة الحارثية",
  room_name: "حلقة نور البيان",
  // AF-049 A5: the server's builder samples (`sample_values`).
  course_name: "مقرر سورة الملك",
  course_surah: "سورة الملك",
  academic_year: "1448هـ",
  achievement: "حفظ جزء عمّ",
  grade: "ممتاز",
  serial: SAMPLE_SERIAL,
  verify_url: `afifa.om/c/${SAMPLE_SERIAL}`,
};

export function placeholderToken(key: PlaceholderKey): string {
  return `{{${key}}}`;
}

const TOKEN_RE = /\{\{\s*([a-z_]+)\s*\}\}/g;

/** Placeholder keys used in a text, in order, without repeats. */
export function placeholdersIn(text: string): string[] {
  const out: string[] = [];
  for (const m of text.matchAll(TOKEN_RE)) {
    const key = m[1]!;
    if (!out.includes(key)) out.push(key);
  }
  return out;
}

export function isPlaceholderKey(key: string): key is PlaceholderKey {
  return (PLACEHOLDER_KEYS as readonly string[]).includes(key);
}

/** Every placeholder used by the document's text blocks. */
export function docPlaceholders(doc: CertificateDoc): string[] {
  const out: string[] = [];
  for (const el of doc.elements) {
    if (el.type !== "text") continue;
    for (const key of placeholdersIn(el.text)) if (!out.includes(key)) out.push(key);
  }
  return out;
}

export interface IssueNeeds {
  room: boolean;
  achievement: boolean;
  grade: boolean;
}

/** What the issue form must ask for, from the placeholder keys a template uses (plan section 4). */
export function needsFromPlaceholders(used: readonly string[]): IssueNeeds {
  return {
    room: used.some(
      (k) => (ROOM_PLACEHOLDERS as readonly string[]).includes(k) || (COURSE_PLACEHOLDERS as readonly string[]).includes(k),
    ),
    achievement: used.includes("achievement"),
    grade: used.includes("grade"),
  };
}

/** AF-049 A5: which of the مقرر's fields a template prints. */
export interface CourseFieldsUse {
  /** Any of «اسم المقرر», «سورة المقرر», «العام الدراسي». */
  any: boolean;
  /** «سورة المقرر». */
  surah: boolean;
  /** Only course fields need the halaqah (no room or أميرة field). */
  only: boolean;
}

export function courseFieldsIn(used: readonly string[]): CourseFieldsUse {
  const any = used.some((k) => (COURSE_PLACEHOLDERS as readonly string[]).includes(k));
  return {
    any,
    surah: used.includes("course_surah"),
    only: any && !used.some((k) => (ROOM_PLACEHOLDERS as readonly string[]).includes(k)),
  };
}

/**
 * AF-049 A5: what the issue page says of the مقرر's fields for the chosen
 * series: `courseFieldsEmpty` in a free halaqah (no مقرر), `courseSurahEmpty`
 * when the template prints the سورة and the مقرر has none, else nothing.
 */
export function courseFieldsNote(
  use: CourseFieldsUse,
  room: { course_id?: string | null; course_surah?: number | null } | null | undefined,
): "courseFieldsEmpty" | "courseSurahEmpty" | null {
  if (!use.any || !room) return null;
  if (!room.course_id) return "courseFieldsEmpty";
  if (use.surah && (room.course_surah == null || room.course_surah < 1 || room.course_surah > 114)) return "courseSurahEmpty";
  return null;
}

export function docNeeds(doc: CertificateDoc): IssueNeeds {
  return needsFromPlaceholders(docPlaceholders(doc));
}

/** A template can be verified when it has a QR element or prints the serial. */
export function docIsVerifiable(doc: CertificateDoc): boolean {
  return doc.elements.some((el) => el.type === "qr") || docPlaceholders(doc).includes("serial");
}

/**
 * Inserts `token` in `text` in place of the selection `[start, end)`.
 * Returns the new text and the caret position just after the token.
 */
export function insertAtCursor(
  text: string,
  start: number | null | undefined,
  end: number | null | undefined,
  token: string,
): { text: string; cursor: number } {
  const len = text.length;
  const s = Math.min(Math.max(start ?? len, 0), len);
  const e = Math.min(Math.max(end ?? s, s), len);
  const next = text.slice(0, s) + token + text.slice(e);
  return { text: next, cursor: s + token.length };
}

/**
 * A block that holds a Quranic verse gets the note of plan 2.5. The document
 * has no "verse" flag (the server refuses unknown fields), so a block counts
 * as a verse when it uses the Amiri Quran font or carries the ornate verse
 * brackets or Quranic annotation marks.
 */
export function isVerseBlock(el: CertificateElement): boolean {
  if (el.type !== "text") return false;
  if (el.font === "Amiri Quran") return true;
  for (const ch of el.text) {
    const c = ch.codePointAt(0)!;
    // ﴾ ﴿, and the Quranic annotation signs U+06D6–U+06ED (waqf marks, small high letters).
    if (c === 0xfd3e || c === 0xfd3f || (c >= 0x06d6 && c <= 0x06ed)) return true;
  }
  return false;
}

// ─── Geometry ────────────────────────────────────────────────────────────

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Rounds to one decimal (the document's precision). */
export function roundMm(v: number): number {
  return Math.round(v * 10) / 10;
}

export function clamp(v: number, min: number, max: number): number {
  return Math.min(Math.max(v, min), max);
}

/** The element's box in mm. A QR is a square of `size`; a line is `w` × `thickness`. */
export function elementBox(el: CertificateElement): Box {
  switch (el.type) {
    case "qr":
      return { x: el.x, y: el.y, w: el.size, h: el.size };
    case "line":
      return { x: el.x, y: el.y, w: el.w, h: el.thickness };
    default:
      return { x: el.x, y: el.y, w: el.w, h: el.h };
  }
}

/** Keeps a box inside the page, rounded to 0.1 mm. */
export function clampBoxToPage(box: Box, page: Pick<PageSpec, "width_mm" | "height_mm">): Box {
  const w = roundMm(clamp(box.w, 1, page.width_mm));
  const h = roundMm(clamp(box.h, 0.1, page.height_mm));
  return {
    x: roundMm(clamp(box.x, 0, page.width_mm - w)),
    y: roundMm(clamp(box.y, 0, page.height_mm - h)),
    w,
    h,
  };
}

/** Applies a new box to an element according to its type. */
export function withBox<T extends CertificateElement>(el: T, box: Box): T {
  switch (el.type) {
    case "qr": {
      const size = roundMm(Math.max(QR_MIN_MM, Math.max(box.w, box.h)));
      return { ...el, x: roundMm(box.x), y: roundMm(box.y), size };
    }
    case "line":
      return { ...el, x: roundMm(box.x), y: roundMm(box.y), w: roundMm(Math.max(1, box.w)) };
    default:
      return { ...el, x: roundMm(box.x), y: roundMm(box.y), w: roundMm(Math.max(1, box.w)), h: roundMm(Math.max(1, box.h)) };
  }
}

/** Moves an element so its top-left corner is at (x, y), inside the page. */
export function withPosition<T extends CertificateElement>(el: T, x: number, y: number, page: PageSpec): T {
  const b = elementBox(el);
  const pos = clampBoxToPage({ ...b, x, y }, page);
  return { ...el, x: pos.x, y: pos.y };
}

// ─── Element factories (centred by default, plan section 5) ──────────────

const ID_PREFIX: Record<ElementType, string> = { text: "t", image: "i", qr: "q", line: "l" };

/** A new id like `t3`, unique in the list. */
export function nextElementId(elements: readonly CertificateElement[], type: ElementType): string {
  const prefix = ID_PREFIX[type];
  const used = new Set(elements.map((e) => e.id));
  let n = 1;
  while (used.has(`${prefix}${n}`)) n += 1;
  return `${prefix}${n}`;
}

/** Box height in mm for `lines` lines of `sizePt` at `lineHeight`. */
export function textHeightMm(sizePt: number, lineHeight: number, lines: number): number {
  return roundMm(Math.ceil(sizePt * PT_MM * lineHeight * lines * 10) / 10);
}

/** A new text block: page width minus 20 mm margins on each side, centred, centre-aligned, RTL. */
export function newTextElement(doc: CertificateDoc, text: string, overrides: Partial<TextElement> = {}): TextElement {
  const { width_mm, height_mm } = doc.page;
  const size_pt = overrides.size_pt ?? 24;
  const line_height = overrides.line_height ?? 1.5;
  const max_lines = overrides.max_lines ?? 2;
  const w = roundMm(Math.max(10, width_mm - 2 * MARGIN_MM));
  const h = overrides.h ?? textHeightMm(size_pt, line_height, max_lines);
  return {
    id: nextElementId(doc.elements, "text"),
    type: "text",
    x: roundMm((width_mm - w) / 2),
    y: roundMm((height_mm - h) / 2),
    w,
    h,
    text,
    font: DEFAULT_FONT,
    weight: 400,
    size_pt,
    min_size_pt: 12,
    color: "#1A1A1A",
    align: "center",
    direction: "rtl",
    line_height,
    max_lines,
    shrink: true,
    opacity: 1,
    ...overrides,
  };
}

/** Default width of a new image by role, in mm. */
export const IMAGE_DEFAULT_WIDTH: Record<ImageRole, number> = { logo: 30, signature: 50, stamp: 30, image: 60 };

/** A new image, centred, keeping the picture's aspect ratio. */
export function newImageElement(
  doc: CertificateDoc,
  role: ImageRole,
  asset: { id: string; width_px: number; height_px: number },
): ImageElement {
  const { width_mm, height_mm } = doc.page;
  const ratio = asset.width_px > 0 && asset.height_px > 0 ? asset.height_px / asset.width_px : 1;
  let w = IMAGE_DEFAULT_WIDTH[role];
  let h = w * ratio;
  if (h > height_mm * 0.6) {
    h = height_mm * 0.6;
    w = h / ratio;
  }
  w = roundMm(Math.min(w, width_mm));
  h = roundMm(Math.max(1, h));
  return {
    id: nextElementId(doc.elements, "image"),
    type: "image",
    role,
    asset_id: asset.id,
    x: roundMm((width_mm - w) / 2),
    y: roundMm((height_mm - h) / 2),
    w,
    h,
    fit: "contain",
    opacity: 1,
  };
}

/** A new QR code, centred. It always carries the verification address. */
export function newQrElement(doc: CertificateDoc): QrElement {
  const { width_mm, height_mm } = doc.page;
  const size = QR_DEFAULT_MM;
  return {
    id: nextElementId(doc.elements, "qr"),
    type: "qr",
    x: roundMm((width_mm - size) / 2),
    y: roundMm((height_mm - size) / 2),
    size,
    color: "#1A1A1A",
    background: "#FFFFFF",
  };
}

/** A new horizontal line (signature line, divider), centred. */
export function newLineElement(doc: CertificateDoc): LineElement {
  const { width_mm, height_mm } = doc.page;
  const w = 60;
  return {
    id: nextElementId(doc.elements, "line"),
    type: "line",
    x: roundMm((width_mm - w) / 2),
    y: roundMm(height_mm / 2),
    w,
    thickness: 0.4,
    color: "#1A1A1A",
  };
}

/** An empty A4 landscape document (used before a template loads). */
export function emptyDoc(): CertificateDoc {
  return {
    v: 1,
    page: { width_mm: 297, height_mm: 210, background_color: "#FFFFFF" },
    digits: "arabic_indic",
    elements: [],
  };
}

/** Centre an element horizontally on the page. */
export function centredHorizontally<T extends CertificateElement>(el: T, page: PageSpec): T {
  const b = elementBox(el);
  return { ...el, x: roundMm((page.width_mm - b.w) / 2) };
}

/** Make an element span the page width minus the margins (not for QR codes). */
export function fullPageWidth<T extends CertificateElement>(el: T, page: PageSpec): T {
  if (el.type === "qr") return el;
  const w = roundMm(Math.max(10, page.width_mm - 2 * MARGIN_MM));
  return { ...el, x: MARGIN_MM, w };
}

/** Relative luminance contrast of two `#RRGGBB` colours (WCAG formula). */
export function contrastRatio(a: string, b: string): number {
  const lum = (hex: string) => {
    const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
    if (!m) return 0;
    const n = parseInt(m[1]!, 16);
    const ch = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((c) => {
      const s = c / 255;
      return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * ch[0]! + 0.7152 * ch[1]! + 0.0722 * ch[2]!;
  };
  const [l1, l2] = [lum(a), lum(b)].sort((x, y) => y - x) as [number, number];
  return (l1 + 0.05) / (l2 + 0.05);
}

export function isHexColor(value: string): boolean {
  return /^#[0-9a-fA-F]{6}$/.test(value);
}

// ─── Starters (created by the server: POST /certificate-templates/from-starter) ──

export const STARTER_KEYS = ["classic", "modern", "blank"] as const;
export type StarterKey = (typeof STARTER_KEYS)[number];

// ─── Serial and verification address ─────────────────────────────────────

const CROCKFORD_FIX: Record<string, string> = { O: "0", I: "1", L: "1" };

/**
 * Formats what a visitor typed as `AF-XXXXX-XXXXX` (plan section 6):
 * case-insensitive, hyphens and spaces ignored, `O`→`0`, `I`/`L`→`1`. Input of
 * another length is returned cleaned (the server answers "unknown").
 */
export function normalizeSerial(input: string): string {
  const raw = input.toUpperCase().replace(/[\s\-‐-―_]/g, "");
  let body: string | null = null;
  if (raw.length === 12 && raw.startsWith("AF")) body = raw.slice(2);
  else if (raw.length === 10) body = raw;
  if (body === null) return raw;
  const fixed = body.replace(/[OIL]/g, (c) => CROCKFORD_FIX[c] ?? c);
  return `AF-${fixed.slice(0, 5)}-${fixed.slice(5)}`;
}

/** The public verification address of a serial on this site. */
export function verifyUrl(serial: string, origin: string = typeof window !== "undefined" ? window.location.origin : ""): string {
  return `${origin}/c/${encodeURIComponent(serial)}`;
}

// ─── API answers (contract: AF-018-contract.md) ──────────────────────────

export interface TemplateListItem {
  id: string;
  name: string;
  kind: CertificateKind;
  status: TemplateStatus;
  teachers_can_issue: boolean;
  version: number;
  issued_count: number;
  thumb_asset_id?: string | null;
  updated_at: string;
  /** Placeholder keys the document uses (contract deviation 1a; older servers omit it). */
  placeholders?: string[];
}

export interface CertificateTemplate {
  id: string;
  name: string;
  kind: CertificateKind;
  status: TemplateStatus;
  teachers_can_issue: boolean;
  version: number;
  doc: CertificateDoc;
  created_at: string;
  updated_at: string;
}

export interface PreviewBox {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
  lines: number;
  size_pt: number;
  overflow: boolean;
  /** Characters found in neither the chosen font nor the fallback. */
  missing_glyphs: string[] | string | null;
}

export interface PreviewError {
  path: string;
  code: string;
}

export interface PreviewResponse {
  png_base64: string;
  width_px: number;
  height_px: number;
  boxes: PreviewBox[];
  errors: PreviewError[];
}

export interface CertificateFont {
  family: string;
  label_ar: string;
  label_en: string;
  weights: number[];
  sample_png_base64?: string | null;
}

export interface CertificateAsset {
  id: string;
  width_px: number;
  height_px: number;
  mime: string;
  byte_size: number;
  original_name?: string | null;
  created_at?: string;
}

export type CertificateStatus = "issued" | "revoked" | "replaced";

export interface HijriParts {
  y: number;
  m: number;
  d: number;
}

export interface IssueCandidate {
  id: string;
  full_name: string;
  short_name: string;
  email?: string | null;
  name_parts_pending: boolean;
  existing: { id: string; serial: string; issued_on: string; status: CertificateStatus }[];
  /** AF-024 phase D (D36): an attendance template in a course series. */
  attendance?: CandidateAttendance;
  /**
   * AF-049 A5 (B3): the الإنجاز the server writes when none is typed, for this
   * template's kind and this series («حفظ سورة الملك», «مقرر سورة الملك»); null
   * without a halaqah, in a free one, or in a مقرر with no سورة.
   */
  achievement_default?: string | null;
}

/** Confirmed حلقات only; `open_sessions` counts the series' open sheets. */
export interface CandidateAttendance {
  attended: number;
  counted: number;
  percent: number | null;
  required: number;
  eligible: boolean;
  open_sessions?: number;
  /** AF-024 phase E: the open sheets themselves, to link to each. */
  open_list?: CandidateOpenSession[];
}

export interface CandidateOpenSession {
  id: string;
  sequence_no: number | null;
  title: string | null;
  scheduled_at: string;
}

export interface Certificate {
  id: string;
  serial: string;
  template_id: string | null;
  template_name: string | null;
  kind: CertificateKind;
  student_id: string;
  printed_name: string;
  current_full_name: string | null;
  name_changed: boolean;
  room_id: string | null;
  room_name: string | null;
  achievement: string | null;
  grade: string | null;
  issued_on: string;
  hijri: HijriParts;
  status: CertificateStatus;
  issued_by: string | null;
  issued_by_name: string | null;
  revoked_at: string | null;
  replaced_by_serial: string | null;
  created_at: string;
  seen_at: string | null;
  /**
   * AF-047: when the student was given it («التسليم»); `null` while it is
   * held («بانتظار التسليم»): she does not see it at all until then.
   */
  released_at?: string | null;
  released_by?: string | null;
  released_by_name?: string | null;
}

/** AF-047: at most this many certificate e-mails may be waiting at once (the server's rule). */
export const CERTIFICATE_EMAIL_LIMIT = 40;
/** AF-047: at most this many ids in one hand-over by selection. */
export const RELEASE_MAX_IDS = 200;

/** AF-047: handed over to the student (her «شهاداتي» shows it). */
export function isHandedOver(c: Pick<Certificate, "released_at">): boolean {
  return !!c.released_at && new Date(c.released_at).getTime() <= Date.now();
}

/** AF-047: in force and not handed over yet: it may be handed over. */
export function isHeld(c: Pick<Certificate, "status" | "released_at">): boolean {
  return c.status === "issued" && !isHandedOver(c);
}

export interface CertificatePage {
  items: Certificate[];
  total: number;
  page: number;
  per_page: number;
  /** AF-047, for holders of `certificates_release`: certificate e-mails queued and not sent yet. */
  certificate_emails_waiting?: number;
  /** AF-047: the most certificate e-mails that may wait at once (40). */
  certificate_email_limit?: number;
}

/** AF-047: `POST /certificates/release`, exactly one of `ids`, `room_id`, `course_id`. */
export type ReleaseBody = (
  | { ids: string[]; room_id?: never; course_id?: never }
  | { room_id: string; ids?: never; course_id?: never }
  | { course_id: string; ids?: never; room_id?: never }
) & { send_email?: boolean };

export interface ReleaseResult {
  released: number;
  skipped: number;
  emails_queued: number;
}

export interface MyCertificates {
  items: Certificate[];
  unseen_count: number;
}

export interface IssueStudent {
  id: string;
  achievement?: string;
  grade?: string;
}

export interface IssueBody {
  template_id: string;
  room_id?: string;
  issued_on: string;
  hijri: HijriParts;
  achievement?: string;
  grade?: string;
  students: IssueStudent[];
  force?: boolean;
  /** Only with `release: true` (AF-047). */
  send_email?: boolean;
  /** AF-047: hand the certificates over at once; default false (held until «تسليم»). */
  release?: boolean;
}

export type VerificationStatus = "valid" | "revoked" | "replaced" | "unknown";

export interface PublicVerification {
  status: VerificationStatus;
  serial?: string;
  kind?: CertificateKind;
  printed_name?: string;
  achievement?: string | null;
  grade?: string | null;
  room_name?: string | null;
  issued_on?: string;
  hijri?: HijriParts;
  replaced_by_serial?: string | null;
}
