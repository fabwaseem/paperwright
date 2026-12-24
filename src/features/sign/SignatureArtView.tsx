// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { css } from "@/components/ui/controls";
import type { Rgb, SignatureArt } from "@/lib/ipc";

/** Shows a signature the way it will be placed. */
export function SignatureArtView({ art, color }: { art: SignatureArt; color: Rgb }) {
  if (art.type === "drawn")
    return (
      <svg viewBox={`0 0 ${art.w} ${art.h}`} className="size-full" aria-hidden="true">
        {art.strokes.map((s, i) => (
          <path key={i} d={smooth(s)} fill="none" stroke={css(color)} strokeWidth={art.pen} strokeLinecap="round" strokeLinejoin="round" />
        ))}
      </svg>
    );
  if (art.type === "typed")
    return (
      <svg viewBox={`0 0 ${Math.max(1, art.text.length) * 22 + 20} 60`} className="size-full" aria-hidden="true">
        <text x="50%" y="42" textAnchor="middle" fontSize="40" fill={css(color)} style={{ fontFamily: `"PW Sign ${art.style}"` }}>
          {art.text}
        </text>
      </svg>
    );
  return <img alt="" draggable={false} src={`data:image/png;base64,${art.data}`} className="size-full object-contain" />;
}

export function smooth(p: [number, number][]): string {
  const [a, ...rest] = p;
  if (!a) return "";
  if (!rest.length) return `M${a[0]} ${a[1]}h.01`;
  let d = `M${a[0]} ${a[1]}`;
  for (let i = 0; i < rest.length - 1; i++) {
    const [q, r] = [rest[i], rest[i + 1]];
    if (q && r) d += `Q${q[0]} ${q[1]} ${(q[0] + r[0]) / 2} ${(q[1] + r[1]) / 2}`;
  }
  const z = rest.at(-1);
  return z ? `${d}L${z[0]} ${z[1]}` : d;
}
