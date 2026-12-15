// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042 (plan 2.4): «شرح بالفيديو» on every screen a video explains. A pill
// in a page's title row; icon only on a tab or a dialog (`compact`), and
// below 360 px of width. Tooltip and accessible name: «فيديو عن هذه الصفحة:
// <title>». Built only from the list the server sent her: no video for her
// on this screen means no button.

import { useContext } from "react";
import { useTranslation } from "react-i18next";
import { QueryClientContext } from "@tanstack/react-query";
import { CirclePlay } from "lucide-react";
import { cn } from "@/lib/utils";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useHelpVideos, videosForScreen, videoTitle } from "../../data/helpVideos";
import { formatLocaleNumber } from "../../lib/formatLocaleNumber";
import { useAuthStore } from "../../stores/authStore";
import { useHelpPlayer } from "./helpPlayerStore";

export interface VideoGuideButtonProps {
  /** A key of `data/helpScreens.ts` (`page` or `page#part`). */
  screen: string;
  /** Icon only (a tab or a dialog). */
  compact?: boolean;
  className?: string;
}

/** Renders nothing outside a query client (a screen rendered on its own). */
export function VideoGuideButton(props: VideoGuideButtonProps) {
  const client = useContext(QueryClientContext);
  return client ? <VideoGuideButtonInner {...props} /> : null;
}

function VideoGuideButtonInner({ screen, compact = false, className }: VideoGuideButtonProps) {
  const { t, i18n } = useTranslation();
  const role = useAuthStore((s) => s.user?.role ?? null);
  const { data: videos } = useHelpVideos();
  const open = useHelpPlayer((s) => s.open);
  const matches = videos ? videosForScreen(videos, screen, role) : [];
  if (matches.length === 0) return null;

  const first = videoTitle(matches[0]!.video, i18n.language);
  const name = t("help.guide.aria", { title: first });
  const count = matches.length;

  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          onClick={() => open(matches, { fromScreen: true })}
          aria-label={count > 1 ? t("help.guide.ariaMany", { title: first, count }) : name}
          data-help-screen={screen}
          className={cn(
            // 32 px tall, 44 px touch area (the ::before extends it).
            "relative inline-flex h-8 shrink-0 items-center gap-1.5 rounded-full border border-[var(--color-primary-light)] bg-[var(--color-primary-tint)] text-sm font-medium text-[var(--color-primary)]",
            "before:absolute before:-inset-x-1 before:-inset-y-1.5 before:content-['']",
            "hover:bg-[#E0E7F7] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--ring)]",
            compact ? "w-8 justify-center" : "px-3 max-[359px]:w-8 max-[359px]:justify-center max-[359px]:px-0",
            className,
          )}
          style={{ fontFamily: "var(--font-ui)" }}
        >
          <CirclePlay className="h-4 w-4 shrink-0" aria-hidden />
          {compact ? null : (
            <span className="whitespace-nowrap max-[359px]:sr-only">
              {t("help.guide.label")}
              {count > 1 ? ` · ${formatLocaleNumber(count, i18n.language)}` : null}
            </span>
          )}
        </button>
      </TooltipTrigger>
      <TooltipContent side="bottom">{name}</TooltipContent>
    </Tooltip>
  );
}
