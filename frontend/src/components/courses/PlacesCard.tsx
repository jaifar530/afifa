// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: the places of حضوري series (study R6, D20). The admin sees
// every institution's places on /admin/settings; a supervisor sees and
// manages the places of the institutions of her أميرات on
// /supervision/places. A place that a series or a حلقة uses cannot be
// deleted; disable it instead.

import { useMemo, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { PageCard } from "../layout/PageCard";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";
import { courseErrorKey, usePlaces, useSavePlace, type Place } from "../../data/courses";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";

const inputClass =
  "w-full min-w-0 rounded-xl border border-gray-200 bg-white px-3 py-2.5 text-base text-[var(--color-text)] md:text-sm";

type Message = { kind: "ok" | "error"; text: string };

function PlaceRow({ place, canManage, onMessage }: { place: Place; canManage: boolean; onMessage: (m: Message) => void }) {
  const { t } = useTranslation();
  const [editing, setEditing] = useState(false);
  const [name, setName] = useState(place.name_ar);
  const onError = (message: string, err: unknown) => {
    const key = courseErrorKey(err);
    onMessage({ kind: "error", text: key ? t(key) : message });
  };
  const save = useSavePlace(() => {
    setEditing(false);
    onMessage({ kind: "ok", text: t("courses.places.saved") });
  }, onError);

  return (
    <li className="flex flex-col gap-2 py-3 sm:flex-row sm:items-center sm:justify-between" data-testid="place-row">
      {editing ? (
        <form
          className="flex min-w-0 flex-1 flex-col gap-2 sm:flex-row"
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim()) save.mutate({ id: place.id, name_ar: name.trim() });
          }}
        >
          <input
            className={inputClass}
            dir="rtl"
            value={name}
            maxLength={120}
            aria-label={t("courses.places.name")}
            onChange={(e) => setName(e.target.value)}
          />
          <div className="flex gap-2">
            <Button type="submit" size="sm" disabled={!name.trim() || save.isPending}>
              {t("common.save")}
            </Button>
            <Button type="button" size="sm" variant="ghost" onClick={() => setEditing(false)}>
              {t("common.cancel")}
            </Button>
          </div>
        </form>
      ) : (
        <div className="min-w-0">
          <p className="break-words font-medium text-[var(--color-text)]">{place.name_ar}</p>
          <p className="text-xs text-[var(--color-text-muted)]">
            {t("courses.places.usedBy", { n: place.used_by })}
          </p>
        </div>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Badge
          variant="outline"
          className={place.enabled ? "border-[#1B5E20]/30 bg-[#E8F5E9] text-[#1B5E20]" : "border-gray-200 bg-gray-50 text-[#6B7280]"}
        >
          {place.enabled ? t("courses.places.enabled") : t("courses.places.disabled")}
        </Badge>
        {canManage && !editing ? (
          <>
            <Button type="button" size="sm" variant="outline" onClick={() => setEditing(true)}>
              {t("common.edit")}
            </Button>
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={save.isPending}
              onClick={() => save.mutate({ id: place.id, enabled: !place.enabled })}
            >
              {place.enabled ? t("courses.places.disable") : t("courses.places.enable")}
            </Button>
            {place.used_by === 0 ? (
              <Button
                type="button"
                size="sm"
                variant="ghost"
                className="text-red-700"
                disabled={save.isPending}
                onClick={() => {
                  if (window.confirm(t("courses.places.deleteConfirm", { name: place.name_ar }))) {
                    save.mutate({ id: place.id, remove: true });
                  }
                }}
              >
                {t("common.delete")}
              </Button>
            ) : null}
          </>
        ) : null}
      </div>
    </li>
  );
}

export function PlacesCard() {
  const forSupervisor = !can(useAuthStore((s) => s.user), "operations_settings");
  const { t } = useTranslation();
  const places = usePlaces();
  const [institution, setInstitution] = useState("");
  const [name, setName] = useState("");
  const [message, setMessage] = useState<Message | null>(null);
  const create = useSavePlace(
    () => {
      setName("");
      setMessage({ kind: "ok", text: t("courses.places.added") });
    },
    (m, err) => {
      const key = courseErrorKey(err);
      setMessage({ kind: "error", text: key ? t(key) : m });
    },
  );

  const data = places.data;
  const institutions = useMemo(() => data?.institutions ?? [], [data]);
  const groups = useMemo(() => {
    const out = new Map<string, { label: string; places: Place[] }>();
    for (const inst of institutions) out.set(inst.code, { label: inst.name_ar, places: [] });
    for (const p of data?.places ?? []) {
      const g = out.get(p.institution_code) ?? { label: p.institution_name ?? p.institution_code, places: [] };
      g.places.push(p);
      out.set(p.institution_code, g);
    }
    return [...out.entries()];
  }, [data, institutions]);
  const chosen = institution || institutions[0]?.code || "";

  function onAdd(e: FormEvent) {
    e.preventDefault();
    setMessage(null);
    if (!chosen || !name.trim()) return;
    create.mutate({ institution_code: chosen, name_ar: name.trim() });
  }

  return (
    <PageCard data-testid="places-card">
      <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("courses.places.title")}</h2>
      <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("courses.places.description")}</p>

      {places.isPending ? (
        <p className="mt-4 text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : places.isError ? (
        <p className="mt-4 text-sm text-red-600" role="alert">
          {t("courses.loadError")}
        </p>
      ) : (
        <>
          {data?.can_manage && institutions.length > 0 ? (
            <form className="mt-4 grid gap-3 sm:grid-cols-[1fr_2fr_auto] sm:items-end" onSubmit={onAdd}>
              <label className="block min-w-0 text-sm font-medium text-[var(--color-text)]">
                {t("courses.places.institution")}
                <select className={`${inputClass} mt-1`} value={chosen} onChange={(e) => setInstitution(e.target.value)}>
                  {institutions.map((i) => (
                    <option key={i.code} value={i.code}>
                      {i.name_ar}
                    </option>
                  ))}
                </select>
              </label>
              <label className="block min-w-0 text-sm font-medium text-[var(--color-text)]">
                {t("courses.places.name")}
                <input
                  className={`${inputClass} mt-1`}
                  dir="rtl"
                  value={name}
                  maxLength={120}
                  placeholder={t("courses.places.namePlaceholder")}
                  onChange={(e) => setName(e.target.value)}
                />
              </label>
              <Button type="submit" disabled={!name.trim() || create.isPending}>
                {t("courses.places.add")}
              </Button>
            </form>
          ) : null}

          {message ? (
            <p
              className={message.kind === "ok" ? "mt-3 text-sm text-[#1B5E20]" : "mt-3 text-sm text-red-600"}
              role={message.kind === "ok" ? "status" : "alert"}
            >
              {message.text}
            </p>
          ) : null}

          {groups.length === 0 ? (
            <p className="mt-4 text-sm text-[var(--color-text-muted)]">
              {t("courses.places.empty")}
              {/* AF-050 (plan 4.6): a مشرفة's institutions come with her أميرات. */}
              {forSupervisor ? <> {t("guidance.empty.placesSupervisor")}</> : null}
            </p>
          ) : (
            <div className="mt-4 space-y-4">
              {groups.map(([code, g]) => (
                <section key={code}>
                  <h3 className="text-sm font-semibold text-[var(--color-text)]">{g.label}</h3>
                  {g.places.length === 0 ? (
                    <p className="mt-1 text-xs text-[var(--color-text-muted)]">{t("courses.places.noneYet")}</p>
                  ) : (
                    <ul className="divide-y divide-gray-100">
                      {g.places.map((p) => (
                        <PlaceRow key={p.id} place={p} canManage={Boolean(data?.can_manage)} onMessage={setMessage} />
                      ))}
                    </ul>
                  )}
                </section>
              ))}
            </div>
          )}
        </>
      )}
    </PageCard>
  );
}
