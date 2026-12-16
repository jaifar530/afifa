// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: certificate endpoints (plan section 8.3 and the AF-018 contract).
// Files and images that need the sign-in are fetched with the bearer token as
// blobs (`responseType: "blob"`); a token never goes into a URL.

import axios from "axios";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { api, getApiBaseUrl } from "../lib/api";
import { certificateKeys } from "../lib/queryKeys";
import type {
  Certificate,
  CertificateAsset,
  CertificateDoc,
  CertificateFont,
  CertificateKind,
  CertificatePage,
  CertificateTemplate,
  IssueBody,
  IssueCandidate,
  MyCertificates,
  PreviewResponse,
  PublicVerification,
  ReleaseBody,
  ReleaseResult,
  StarterKey,
  TemplateListItem,
} from "../lib/certificates";

/** Lists may come as an array or as `{items}`. */
function itemsOf<T>(data: T[] | { items: T[] } | null | undefined): T[] {
  if (Array.isArray(data)) return data;
  return data?.items ?? [];
}

// ─── Templates ───────────────────────────────────────────────────────────

export function useCertificateTemplates(enabled = true) {
  return useQuery({
    queryKey: certificateKeys.templateList(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<TemplateListItem[] | { items: TemplateListItem[] }>("certificate-templates", {
        signal,
      });
      return itemsOf(data);
    },
    enabled,
    staleTime: 30_000,
  });
}

export function useCertificateTemplate(id: string | undefined, enabled = true) {
  return useQuery({
    queryKey: certificateKeys.template(id ?? ""),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<CertificateTemplate>(`certificate-templates/${id}`, { signal });
      return data;
    },
    enabled: !!id && enabled,
    // The builder owns the document once loaded; never refetch it under her.
    staleTime: Infinity,
    refetchOnWindowFocus: false,
  });
}

export async function createTemplateFromStarter(body: {
  starter: StarterKey;
  name: string;
  kind: CertificateKind;
}): Promise<CertificateTemplate> {
  const { data } = await api.post<CertificateTemplate>("certificate-templates/from-starter", body);
  return data;
}

export interface SaveTemplateBody {
  name: string;
  kind: CertificateKind;
  teachers_can_issue: boolean;
  doc: CertificateDoc;
  version: number;
}

/** `PUT /certificate-templates/{id}`; a stale `version` answers 409 `certificate_template_conflict`. */
export async function saveTemplate(id: string, body: SaveTemplateBody): Promise<CertificateTemplate> {
  const { data } = await api.put<CertificateTemplate>(`certificate-templates/${id}`, body);
  return data;
}

export async function templateAction(
  id: string,
  action: "publish" | "archive" | "duplicate",
): Promise<CertificateTemplate | null> {
  const { data } = await api.post<CertificateTemplate | null>(`certificate-templates/${id}/${action}`);
  return data ?? null;
}

export async function deleteTemplate(id: string): Promise<void> {
  await api.delete(`certificate-templates/${id}`);
}

export interface PreviewRequest {
  doc: CertificateDoc;
  long_name?: boolean;
  width_px?: number;
  sample?: { student_id: string };
}

/** `POST /certificate-templates/preview`: a server render with sample values; nothing is stored. */
export async function fetchTemplatePreview(body: PreviewRequest, signal?: AbortSignal): Promise<PreviewResponse> {
  const { data } = await api.post<PreviewResponse>("certificate-templates/preview", body, { signal });
  return data;
}

export function useCertificateFonts(enabled = true) {
  return useQuery({
    queryKey: certificateKeys.fonts(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<CertificateFont[] | { items: CertificateFont[] }>("certificate-fonts", {
        signal,
      });
      return itemsOf(data);
    },
    enabled,
    staleTime: Infinity,
  });
}

// ─── Assets ──────────────────────────────────────────────────────────────

export function useCertificateAssets(enabled = true) {
  return useQuery({
    queryKey: certificateKeys.assets(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<CertificateAsset[] | { items: CertificateAsset[] }>("certificate-assets", {
        signal,
      });
      return itemsOf(data);
    },
    enabled,
  });
}

/** Upload as a raw body with the file's own type (PNG or JPEG); same bytes return the existing id. */
export async function uploadCertificateAsset(file: File, use: "background" | "image"): Promise<CertificateAsset> {
  const { data } = await api.post<CertificateAsset>("certificate-assets", file, {
    params: { use, name: file.name },
    headers: { "Content-Type": file.type || "application/octet-stream" },
    timeout: 120_000,
    transformRequest: [(body) => body],
  });
  return data;
}

// ─── Issuing ─────────────────────────────────────────────────────────────

export function useIssueCandidates(templateId: string | null, roomId: string | null, enabled = true) {
  return useQuery({
    queryKey: certificateKeys.candidates(templateId ?? "", roomId),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<IssueCandidate[] | { items: IssueCandidate[] }>(
        "certificates/issue-candidates",
        { signal, params: { template_id: templateId, ...(roomId ? { room_id: roomId } : {}) } },
      );
      return itemsOf(data);
    },
    enabled: !!templateId && !!roomId && enabled,
  });
}

export async function issueCertificates(body: IssueBody): Promise<Certificate[]> {
  const { data } = await api.post<Certificate[] | { items: Certificate[] }>("certificates", body, {
    timeout: 120_000,
  });
  return itemsOf(data);
}

/**
 * The confirm step's render for the first student (contract deviation 1c:
 * `POST /certificates/preview`). Rejects when the server does not offer it.
 */
export async function fetchIssuePreview(
  body: IssueBody,
  signal?: AbortSignal,
): Promise<Pick<PreviewResponse, "png_base64" | "width_px" | "height_px">> {
  const { data } = await api.post<PreviewResponse>("certificates/preview", body, { signal });
  return data;
}

// ─── Lists ───────────────────────────────────────────────────────────────

export const CERTIFICATES_PER_PAGE = 20;

export interface CertificateFilters {
  /** 1-based. */
  page: number;
  status?: string;
  templateId?: string;
  roomId?: string;
  q?: string;
  /** AF-047: "false" held («بانتظار التسليم»), "true" handed over. */
  released?: "true" | "false";
  /** AF-047: the مقرر of the حلقة (platform team). */
  courseId?: string;
  /** Default {@link CERTIFICATES_PER_PAGE}. */
  perPage?: number;
}

export function useCertificatesList(filters: CertificateFilters, enabled = true) {
  return useQuery({
    queryKey: certificateKeys.list({ ...filters }),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<CertificatePage>("certificates", {
        signal,
        params: {
          page: filters.page,
          per_page: filters.perPage ?? CERTIFICATES_PER_PAGE,
          ...(filters.status ? { status: filters.status } : {}),
          ...(filters.templateId ? { template_id: filters.templateId } : {}),
          ...(filters.roomId ? { room_id: filters.roomId } : {}),
          ...(filters.courseId ? { course_id: filters.courseId } : {}),
          ...(filters.released ? { released: filters.released } : {}),
          ...(filters.q?.trim() ? { q: filters.q.trim() } : {}),
        },
      });
      return {
        items: data?.items ?? [],
        total: data?.total ?? 0,
        page: data?.page ?? filters.page,
        per_page: data?.per_page ?? CERTIFICATES_PER_PAGE,
        ...(typeof data?.certificate_emails_waiting === "number"
          ? { certificate_emails_waiting: data.certificate_emails_waiting }
          : {}),
        ...(typeof data?.certificate_email_limit === "number"
          ? { certificate_email_limit: data.certificate_email_limit }
          : {}),
      } satisfies CertificatePage;
    },
    enabled,
    placeholderData: keepPreviousData,
  });
}

/**
 * AF-047: how many certificates wait to be handed over in a حلقة or a مقرر
 * (or in her whole list), and how many certificate e-mails are queued. One
 * row asked for: only the counts are used.
 */
export function useHeldCertificates(scope: { roomId?: string; courseId?: string }, enabled = true) {
  return useCertificatesList(
    { page: 1, perPage: 1, status: "issued", released: "false", roomId: scope.roomId, courseId: scope.courseId },
    enabled,
  );
}

/** AF-047: `POST /certificates/release` («تسليم»). */
export async function releaseCertificates(body: ReleaseBody): Promise<ReleaseResult> {
  const { data } = await api.post<ReleaseResult>("certificates/release", body, { timeout: 120_000 });
  return {
    released: data?.released ?? 0,
    skipped: data?.skipped ?? 0,
    emails_queued: data?.emails_queued ?? 0,
  };
}

/** `GET /certificates/mine`: her issued certificates and how many she has not seen. */
export function useMyCertificates(enabled = true) {
  return useQuery({
    queryKey: certificateKeys.mine(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<MyCertificates>("certificates/mine", { signal });
      return { items: data?.items ?? [], unseen_count: data?.unseen_count ?? 0 } satisfies MyCertificates;
    },
    enabled,
    staleTime: 60_000,
  });
}

export async function markMyCertificatesSeen(): Promise<void> {
  await api.post("certificates/mine/seen");
}

export async function revokeCertificate(id: string, reason: string): Promise<Certificate | null> {
  const { data } = await api.post<Certificate | null>(`certificates/${id}/revoke`, { reason });
  return data ?? null;
}

export async function reissueCertificate(id: string): Promise<Certificate> {
  const { data } = await api.post<Certificate>(`certificates/${id}/reissue`);
  return data;
}

// ─── Files (blobs with the bearer token) ─────────────────────────────────

/** Fetches an authenticated file as a Blob. */
export async function fetchBlob(path: string, params?: Record<string, string | number>, signal?: AbortSignal): Promise<Blob> {
  const { data } = await api.get<Blob>(path, { params, signal, responseType: "blob", timeout: 120_000 });
  return data;
}

/** Saves a Blob as a download. */
export function saveBlob(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = filename;
  anchor.rel = "noopener";
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  // Give the browser a moment to start the download before the URL goes.
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function fileSafe(name: string): string {
  return name.replace(/[\\/:*?"<>|]+/g, "-").trim() || "certificate";
}

export async function downloadCertificateFile(cert: Pick<Certificate, "id" | "serial">, format: "pdf" | "png") {
  const blob = await fetchBlob(`certificates/${cert.id}/file.${format}`);
  saveBlob(blob, `${fileSafe(cert.serial)}.${format}`);
}

export async function downloadTemplatePreviewPdf(template: Pick<CertificateTemplate, "id" | "name">) {
  const blob = await fetchBlob(`certificate-templates/${template.id}/preview.pdf`);
  saveBlob(blob, `${fileSafe(template.name)}.pdf`);
}

// ─── Public verification (no sign-in) ────────────────────────────────────

/**
 * `GET /api/public/certificates/{serial}`. Bare axios: no token, and no
 * redirect to the sign-in page. A 404 means "unknown"; other failures throw.
 */
export async function fetchPublicVerification(serial: string, signal?: AbortSignal): Promise<PublicVerification> {
  try {
    const { data } = await axios.get<PublicVerification>(
      `${getApiBaseUrl()}/public/certificates/${encodeURIComponent(serial)}`,
      { signal, timeout: 20_000 },
    );
    return data;
  } catch (err) {
    if (axios.isAxiosError(err) && err.response?.status === 404) {
      return { status: "unknown", serial };
    }
    throw err;
  }
}
