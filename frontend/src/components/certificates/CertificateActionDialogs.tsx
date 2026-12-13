// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: revoke (a reason is required, kept and never shown publicly) and
// re-issue (new serial, current name; the old one becomes "replaced").

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Modal } from "../ui/Modal";
import { Button } from "../ui/Button";
import { reissueCertificate, revokeCertificate } from "../../data/certificates";
import { certificateErrorMessage } from "../../lib/certificateErrors";
import { certificateKeys } from "../../lib/queryKeys";
import type { Certificate } from "../../lib/certificates";
import { ltr } from "../../lib/certificateFormat";

export function RevokeCertificateDialog({
  cert,
  onClose,
  onDone,
}: {
  cert: Certificate | null;
  onClose: () => void;
  onDone: (message: string) => void;
}) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const [reason, setReason] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  function close() {
    setReason("");
    setError(null);
    onClose();
  }

  async function submit() {
    if (!cert) return;
    if (!reason.trim()) {
      setError(t("certificates.revoke.reasonRequired"));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await revokeCertificate(cert.id, reason.trim());
      await qc.invalidateQueries({ queryKey: certificateKeys.all });
      onDone(t("certificates.revoke.done", { serial: ltr(cert.serial) }));
      close();
    } catch (err) {
      setError(certificateErrorMessage(t, err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal open={!!cert} title={t("certificates.revoke.title")} onClose={close}>
      {cert ? (
        <form
          className="space-y-4"
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <p className="text-sm leading-relaxed text-[var(--color-text)]">
            {t("certificates.revoke.body", { serial: ltr(cert.serial), name: cert.printed_name })}
          </p>
          <div>
            <label htmlFor="revoke-reason" className="mb-1.5 block text-sm font-medium text-[var(--color-text)]">
              {t("certificates.revoke.reason")}
            </label>
            <textarea
              id="revoke-reason"
              value={reason}
              onChange={(e) => setReason(e.target.value)}
              rows={3}
              maxLength={500}
              className="w-full rounded-xl border border-input bg-[var(--color-surface)] px-3.5 py-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50"
              aria-invalid={!!error}
            />
          </div>
          {error ? (
            <p className="text-sm text-red-600" role="alert">
              {error}
            </p>
          ) : null}
          <div className="flex flex-wrap justify-end gap-2">
            <Button type="button" variant="outline" onClick={close}>
              {t("certificates.revoke.cancel")}
            </Button>
            <Button type="submit" variant="danger" loading={busy}>
              {t("certificates.revoke.confirm")}
            </Button>
          </div>
        </form>
      ) : null}
    </Modal>
  );
}

export function ReissueCertificateDialog({
  cert,
  onClose,
  onDone,
}: {
  cert: Certificate | null;
  onClose: () => void;
  onDone: (message: string) => void;
}) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  function close() {
    setError(null);
    onClose();
  }

  async function submit() {
    if (!cert) return;
    setBusy(true);
    setError(null);
    try {
      const fresh = await reissueCertificate(cert.id);
      await qc.invalidateQueries({ queryKey: certificateKeys.all });
      onDone(t("certificates.reissue.done", { serial: ltr(fresh?.serial) }));
      close();
    } catch (err) {
      setError(certificateErrorMessage(t, err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal open={!!cert} title={t("certificates.reissue.title")} onClose={close}>
      {cert ? (
        <div className="space-y-4">
          <p className="text-sm leading-relaxed text-[var(--color-text)]">
            {t("certificates.reissue.body", {
              serial: ltr(cert.serial),
              name: cert.current_full_name || cert.printed_name,
            })}
          </p>
          {error ? (
            <p className="text-sm text-red-600" role="alert">
              {error}
            </p>
          ) : null}
          <div className="flex flex-wrap justify-end gap-2">
            <Button type="button" variant="outline" onClick={close}>
              {t("certificates.reissue.cancel")}
            </Button>
            <Button type="button" loading={busy} onClick={() => void submit()}>
              {t("certificates.reissue.confirm")}
            </Button>
          </div>
        </div>
      ) : null}
    </Modal>
  );
}
