// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import type { ReactNode } from "react";

import { cn } from "@/lib/utils";
import { Dialog, DialogContent, DialogTitle } from "./dialog";

interface ModalProps {
  open: boolean;
  title: string;
  onClose: () => void;
  children: ReactNode;
  contentClassName?: string;
}

/**
 * Never taller than the window (dynamic viewport height, so phone browser bars count):
 * the title and close button stay put and the body scrolls inside the dialog,
 * while the page behind stays locked by the Radix dialog.
 */
export function Modal({ open, title, onClose, children, contentClassName }: ModalProps) {
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogContent
        showCloseButton
        className={cn(
          "flex w-[calc(100%-1rem)] max-w-lg flex-col gap-0 overflow-hidden rounded-2xl border border-gray-100 bg-[var(--color-surface)] px-5 py-6 shadow-xl sm:max-w-lg sm:px-8 sm:py-7",
          contentClassName,
        )}
        style={{ fontFamily: "var(--font-ui)" }}
      >
        <DialogTitle className="mb-4 shrink-0 pe-8 text-lg font-bold text-[var(--color-text)]">{title}</DialogTitle>
        <div
          data-slot="modal-body"
          className="-m-1 grid min-h-0 flex-1 content-start overflow-y-auto overscroll-contain p-1"
        >
          {children}
        </div>
      </DialogContent>
    </Dialog>
  );
}
