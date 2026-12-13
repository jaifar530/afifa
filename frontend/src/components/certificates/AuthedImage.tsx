// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: an <img> for an endpoint that needs the sign-in (thumbnails,
// uploaded assets), loaded as a blob object URL. On failure (403, 404, 410…)
// it shows a plain icon instead.

import { Award } from "lucide-react";
import { cn } from "@/lib/utils";
import { useAuthedBlobUrl } from "../../hooks/useAuthedBlobUrl";

export function AuthedImage({
  path,
  params,
  alt,
  className,
  imgClassName,
}: {
  path: string | null;
  params?: Record<string, string | number>;
  alt: string;
  className?: string;
  imgClassName?: string;
}) {
  const { src, loading } = useAuthedBlobUrl(path, params);
  return (
    <div className={cn("relative flex items-center justify-center overflow-hidden bg-[var(--color-bg)]", className)}>
      {src ? (
        <img src={src} alt={alt} className={cn("h-full w-full object-contain", imgClassName)} decoding="async" />
      ) : loading ? (
        <div className="h-full w-full animate-pulse bg-gray-100" aria-hidden />
      ) : (
        <Award className="size-10 text-[var(--color-gold)]" aria-label={alt} role="img" />
      )}
    </div>
  );
}
