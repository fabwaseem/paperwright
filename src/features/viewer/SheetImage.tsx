// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useEffect, useState } from "react";
import { pageUrl } from "@/lib/ipc";

/** The most pixels across one picture may have; Rust caps the area as well. */
const MAX = 5000;

/**
 * A page picture that never blinks: the old one stays, scaled, until the new one
 * has loaded on top of it.
 */
export function SheetImage({
  doc,
  rev,
  page,
  width,
  annots = true,
  onShown,
}: {
  doc: number;
  rev: number;
  page: number;
  width: number;
  annots?: boolean;
  onShown?: (rev: number) => void;
}) {
  const want = pageUrl(doc, rev, page, Math.max(8, Math.min(MAX, Math.ceil(width * devicePixelRatio))), annots);
  const [shown, setShown] = useState<string | null>(null);
  const [next, setNext] = useState<string | null>(null);
  const [tries, setTries] = useState(0);
  useEffect(() => {
    if (want === shown) return setNext(null);
    // Let a zoom gesture or a fast scroll settle before asking for pixels.
    const t = setTimeout(
      () => {
        setNext(want);
        setTries(0);
      },
      shown ? 90 : 40,
    );
    return () => clearTimeout(t);
  }, [want, shown]);
  const list = [shown, next !== shown ? next : null].filter((u): u is string => !!u);
  return (
    <span className="absolute inset-0 block overflow-hidden" aria-hidden="true">
      {tries > 2 && !shown && (
        <span className="absolute inset-0 grid place-items-center p-2 text-center text-sm text-neutral-600">
          This page could not be drawn.
        </span>
      )}
      {list.map((u) => (
        <img
          key={u === next ? `${u}#${tries}` : u}
          src={u}
          alt=""
          draggable={false}
          className="absolute inset-0 size-full"
          onLoad={() => {
            if (u !== next) return;
            setShown(u);
            setNext(null);
            onShown?.(rev);
          }}
          onError={() => u === next && tries < 3 && setTimeout(() => setTries((n) => n + 1), 250)}
        />
      ))}
    </span>
  );
}
