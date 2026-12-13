// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: choose or upload an image (plan section 5). PNG or JPEG only;
// 12 MB for a page background, 4 MB for any other image. The dialog states
// the recommended background size, JPEG for photos, and PNG with a
// transparent background for a signature or a stamp.

import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Upload } from "lucide-react";
import { Modal } from "../../ui/Modal";
import { Button } from "../../ui/Button";
import { AuthedImage } from "../AuthedImage";
import { uploadCertificateAsset, useCertificateAssets } from "../../../data/certificates";
import { certificateErrorMessage } from "../../../lib/certificateErrors";
import { certificateKeys } from "../../../lib/queryKeys";
import {
  BACKGROUND_MAX_BYTES,
  IMAGE_MAX_BYTES,
  recommendedBackgroundPx,
  type CertificateAsset,
  type PageSpec,
} from "../../../lib/certificates";

const ACCEPTED = ["image/png", "image/jpeg"];

export function AssetPicker({
  open,
  use,
  page,
  onClose,
  onChoose,
}: {
  open: boolean;
  use: "background" | "image";
  page: PageSpec;
  onClose: () => void;
  onChoose: (asset: CertificateAsset) => void;
}) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const assets = useCertificateAssets(open);
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const maxBytes = use === "background" ? BACKGROUND_MAX_BYTES : IMAGE_MAX_BYTES;
  const maxMb = maxBytes / (1024 * 1024);
  const rec = recommendedBackgroundPx(page);

  async function upload(file: File) {
    setError(null);
    if (!ACCEPTED.includes(file.type)) {
      setError(t("certificates.builder.assets.badType"));
      return;
    }
    if (file.size > maxBytes) {
      setError(t("certificates.builder.assets.tooLarge", { max: maxMb }));
      return;
    }
    setBusy(true);
    try {
      const asset = await uploadCertificateAsset(file, use);
      await qc.invalidateQueries({ queryKey: certificateKeys.assets() });
      onChoose(asset);
    } catch (err) {
      setError(certificateErrorMessage(t, err));
    } finally {
      setBusy(false);
      if (input.current) input.current.value = "";
    }
  }

  return (
    <Modal
      open={open}
      title={use === "background" ? t("certificates.builder.assets.backgroundTitle") : t("certificates.builder.assets.title")}
      onClose={onClose}
      contentClassName="sm:max-w-2xl"
    >
      <div className="space-y-4">
        <div className="space-y-1 rounded-xl bg-[var(--color-primary-tint)] px-3 py-2 text-xs text-[var(--color-text)]">
          <p>{t("certificates.builder.assets.formats", { max: maxMb })}</p>
          {use === "background" ? (
            <p data-testid="asset-background-note">{t("certificates.builder.assets.backgroundNote", { w: rec.w, h: rec.h })}</p>
          ) : (
            <p>{t("certificates.builder.assets.imageNote")}</p>
          )}
        </div>
        <div>
          <input
            ref={input}
            type="file"
            accept={ACCEPTED.join(",")}
            className="sr-only"
            id="certificate-asset-upload"
            onChange={(e) => {
              const file = e.target.files?.[0];
              if (file) void upload(file);
            }}
          />
          <Button type="button" loading={busy} onClick={() => input.current?.click()}>
            <Upload aria-hidden />
            {busy ? t("certificates.builder.assets.uploading") : t("certificates.builder.assets.upload")}
          </Button>
        </div>
        {error ? (
          <p className="text-sm text-red-600" role="alert">
            {error}
          </p>
        ) : null}
        <div>
          <h3 className="mb-2 text-sm font-semibold">{t("certificates.builder.assets.library")}</h3>
          {(assets.data ?? []).length === 0 ? (
            <p className="text-sm text-[var(--color-text-muted)]">{t("certificates.builder.assets.empty")}</p>
          ) : (
            <ul className="grid grid-cols-2 gap-2 sm:grid-cols-3">
              {(assets.data ?? []).map((a) => (
                <li key={a.id}>
                  <button
                    type="button"
                    className="flex w-full flex-col overflow-hidden rounded-xl border border-gray-200 text-start hover:border-[var(--color-primary)]"
                    onClick={() => onChoose(a)}
                    aria-label={`${t("certificates.builder.assets.choose")} ${a.original_name ?? ""}`}
                  >
                    <AuthedImage
                      path={`certificate-assets/${a.id}`}
                      alt={a.original_name ?? ""}
                      className="aspect-[4/3] w-full bg-[repeating-conic-gradient(#f3f4f6_0%_25%,#fff_0%_50%)] bg-[length:16px_16px]"
                    />
                    <span className="truncate px-2 pt-1 text-xs font-medium">{a.original_name ?? ""}</span>
                    <span className="px-2 pb-1.5 text-[11px] text-[var(--color-text-muted)]" dir="ltr">
                      {t("certificates.builder.assets.dims", { w: a.width_px, h: a.height_px })}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>
    </Modal>
  );
}
