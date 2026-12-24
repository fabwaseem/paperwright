// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import type { ReactNode } from "react";
import { Choice, css, INKS, NumberField, Range, Swatches, TextField, Toggle } from "@/components/ui/controls";
import type { Compress, Numbering, Protect, Watermark } from "@/lib/ipc";

/** Option forms shared by the Tools panel and Batch. */
export const start = {
  compress: { dpi: 150, quality: 75, strip: false } as Compress,
  protect: { openPassword: "", ownerPassword: "", allowPrint: true, allowCopy: true, allowEdit: true, allowAnnotate: true } as Protect,
  watermark: { text: "DRAFT", size: 72, angle: 45, opacity: 0.2, color: [0.1, 0.1, 0.1], behind: false, pages: [] } as Watermark,
  numbering: {
    format: "Page {n} of {total}",
    align: "center",
    top: false,
    size: 10,
    margin: 28,
    start: 1,
    skipFirst: false,
    pages: [],
  } as Numbering,
};
type Form<T> = { value: T; onValue: (v: T) => void };

const levels: Record<string, [string, Partial<Compress>]> = {
  light: ["Best quality (220 dpi)", { dpi: 220, quality: 85 }],
  medium: ["Balanced (150 dpi)", { dpi: 150, quality: 75 }],
  strong: ["Smallest (96 dpi)", { dpi: 96, quality: 55 }],
};
export function CompressForm({ value, onValue }: Form<Compress>) {
  const at = Object.entries(levels).find(([, [, c]]) => c.dpi === value.dpi)?.[0] ?? "medium";
  return (
    <>
      <Choice
        label="Picture quality"
        value={at}
        onValue={(k) => onValue({ ...value, ...levels[k]?.[1] })}
        options={Object.entries(levels).map(([k, [l]]) => [k, l])}
      />
      <Toggle
        label="Remove hidden details"
        hint="Author, history, attachments and scripts"
        value={value.strip}
        onValue={(strip) => onValue({ ...value, strip })}
      />
    </>
  );
}
export function ProtectForm({ value, onValue, confirm }: Form<Protect> & { confirm?: ReactNode }) {
  const set = (v: Partial<Protect>) => onValue({ ...value, ...v });
  return (
    <>
      <TextField
        label="Password to open"
        type="password"
        autoComplete="new-password"
        value={value.openPassword}
        onValue={(openPassword) => set({ openPassword })}
        hint="If you lose it, the copy cannot be opened. There is no way around it."
      />
      {confirm}
      <TextField
        label="Owner password (optional)"
        type="password"
        autoComplete="new-password"
        value={value.ownerPassword}
        onValue={(ownerPassword) => set({ ownerPassword })}
        hint="Lifts the limits below."
      />
      <Toggle label="Allow printing" value={value.allowPrint} onValue={(allowPrint) => set({ allowPrint })} />
      <Toggle label="Allow copying text" value={value.allowCopy} onValue={(allowCopy) => set({ allowCopy })} />
      <Toggle label="Allow comments and filling" value={value.allowAnnotate} onValue={(allowAnnotate) => set({ allowAnnotate })} />
      <Toggle label="Allow other changes" value={value.allowEdit} onValue={(allowEdit) => set({ allowEdit })} />
      <p className="text-sm text-ink-2">AES-256 encryption. The limits depend on other programs respecting them; the password does not.</p>
    </>
  );
}
export function WatermarkForm({ value, onValue }: Form<Watermark>) {
  const set = (v: Partial<Watermark>) => onValue({ ...value, ...v });
  return (
    <>
      <div
        className="relative mx-auto grid aspect-[1/1.3] w-28 place-items-center overflow-hidden bg-white shadow-sheet"
        aria-hidden="true"
      >
        <svg viewBox="0 0 100 130" className="absolute inset-0" aria-hidden="true">
          {Array.from({ length: 11 }, (_, i) => (
            <rect key={i} x="14" y={18 + i * 9} width={i % 4 === 3 ? 40 : 72} height="2.4" fill="#c9cfcc" />
          ))}
          <text
            x="50"
            y="65"
            textAnchor="middle"
            dominantBaseline="middle"
            fontSize={value.size * 0.17}
            fontWeight="700"
            fill={css(value.color, value.opacity)}
            transform={`rotate(${-value.angle} 50 65)`}
          >
            {value.text}
          </text>
        </svg>
      </div>
      <TextField label="Text" value={value.text} maxLength={80} onValue={(text) => set({ text })} />
      <Swatches label="Colour" value={value.color} onValue={(color) => set({ color })} colors={INKS} />
      <Range label="Size" value={value.size} min={12} max={160} show={(n) => `${n} pt`} onValue={(size) => set({ size })} />
      <Range
        label="Opacity"
        value={Math.round(value.opacity * 100)}
        min={5}
        max={100}
        step={5}
        show={(n) => `${n}%`}
        onValue={(n) => set({ opacity: n / 100 })}
      />
      <Range label="Angle" value={value.angle} min={-90} max={90} step={5} show={(n) => `${n}°`} onValue={(angle) => set({ angle })} />
      <Toggle label="Behind the text" value={value.behind} onValue={(behind) => set({ behind })} />
    </>
  );
}
const patterns = ["Page {n} of {total}", "Page {n}", "{n}", "{n} / {total}"];
export function NumberingForm({ value, onValue }: Form<Numbering>) {
  const set = (v: Partial<Numbering>) => onValue({ ...value, ...v });
  return (
    <>
      <Choice
        label="Pattern"
        value={value.format}
        onValue={(format) => set({ format })}
        options={patterns.map((p) => [p, p.replace("{n}", "3").replace("{total}", "12")])}
      />
      <Choice
        label="Position"
        value={`${value.top ? "top" : "bottom"}-${value.align}`}
        onValue={(v) => set({ top: v.startsWith("top"), align: v.split("-")[1] as Numbering["align"] })}
        options={[
          ["bottom-left", "Bottom left"],
          ["bottom-center", "Bottom centre"],
          ["bottom-right", "Bottom right"],
          ["top-left", "Top left"],
          ["top-center", "Top centre"],
          ["top-right", "Top right"],
        ]}
      />
      <div className="grid grid-cols-2 gap-2">
        <NumberField label="Start at" value={value.start} min={0} max={99999} onValue={(start) => set({ start })} />
        <NumberField label="Text size" unit="pt" value={value.size} min={6} max={36} onValue={(size) => set({ size })} />
      </div>
      <Toggle label="Leave out the first page" value={value.skipFirst} onValue={(skipFirst) => set({ skipFirst })} />
    </>
  );
}
