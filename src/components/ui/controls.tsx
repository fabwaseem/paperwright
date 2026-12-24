// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { Select as S } from "@base-ui/react/select";
import { Slider as Sl } from "@base-ui/react/slider";
import { Switch as Sw } from "@base-ui/react/switch";
import { Tooltip } from "@base-ui/react/tooltip";
import clsx from "clsx";
import { Check, ChevronDown, LoaderCircle, type LucideIcon } from "lucide-react";
import { type ComponentProps, type ReactElement, type ReactNode, useId } from "react";
import { keysShown } from "@/lib/platform";

export function Tip({
  label,
  keys,
  side = "bottom",
  children,
}: {
  label: string;
  keys?: string;
  side?: "top" | "bottom" | "left" | "right";
  children: ReactElement;
}) {
  return (
    <Tooltip.Root>
      <Tooltip.Trigger render={children as ReactElement<Record<string, unknown>>} />
      <Tooltip.Portal>
        <Tooltip.Positioner side={side} sideOffset={6} className="z-50">
          <Tooltip.Popup className="pop flex max-w-64 items-center gap-2 rounded bg-ink px-2 py-1 text-sm text-chrome shadow-float">
            {label}
            {keys && <span className="num opacity-70">{keysShown(keys)}</span>}
          </Tooltip.Popup>
        </Tooltip.Positioner>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

type Tone = "plain" | "main" | "quiet" | "cut";
const tones: Record<Tone, string> = {
  plain: "bg-raised border border-edge-strong/60 hover:bg-hover active:bg-press",
  main: "bg-bind text-on-bind hover:bg-bind-hover active:brightness-90 border border-transparent",
  quiet: "border border-transparent hover:bg-hover active:bg-press",
  cut: "bg-cut text-chrome hover:brightness-95 active:brightness-90 border border-transparent",
};

export function Button({
  tone = "plain",
  busy,
  icon: Icon,
  className,
  children,
  ...p
}: ComponentProps<"button"> & { tone?: Tone; busy?: boolean; icon?: LucideIcon }) {
  return (
    <button
      type="button"
      {...p}
      data-main={tone === "main" || undefined}
      aria-busy={busy || undefined}
      disabled={p.disabled || busy}
      className={clsx(
        "inline-flex h-7 shrink-0 items-center justify-center gap-1.5 rounded px-3 font-medium whitespace-nowrap transition-colors duration-100 disabled:opacity-45",
        tones[tone],
        className,
      )}
    >
      {busy ? <LoaderCircle size={14} className="animate-spin" /> : Icon && <Icon size={15} strokeWidth={1.75} />}
      {children}
    </button>
  );
}

export function IconButton({
  icon: Icon,
  label,
  keys,
  on,
  side,
  size = 30,
  className,
  ...p
}: Omit<ComponentProps<"button">, "children"> & {
  icon: LucideIcon;
  label: string;
  keys?: string;
  on?: boolean;
  side?: "top" | "bottom" | "left" | "right";
  size?: number;
}) {
  return (
    <Tip label={label} keys={keys} side={side}>
      <button
        type="button"
        aria-label={label}
        aria-pressed={on}
        {...p}
        style={{ width: size, height: size, ...p.style }}
        className={clsx(
          "grid shrink-0 place-items-center rounded transition-colors duration-100 disabled:opacity-35",
          on ? "bg-bind text-on-bind hover:bg-bind-hover" : "text-ink hover:bg-hover active:bg-press disabled:hover:bg-transparent",
          className,
        )}
      >
        <Icon size={17} strokeWidth={1.75} />
      </button>
    </Tip>
  );
}

export const fieldClass =
  "h-7 w-full rounded border border-edge-strong/70 bg-raised px-2 hover:border-edge-strong focus:border-bind focus:outline-1 focus:outline-bind disabled:opacity-50";

export function Labeled({
  label,
  hint,
  error,
  children,
}: {
  label: string;
  hint?: string;
  error?: string;
  children: (id: string) => ReactNode;
}) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-sm text-ink-2">
        {label}
      </label>
      {children(id)}
      {error ? <p className="text-sm text-cut">{error}</p> : hint && <p className="text-sm text-ink-2">{hint}</p>}
    </div>
  );
}

export function TextField({
  label,
  hint,
  error,
  value,
  onValue,
  className,
  ...p
}: Omit<ComponentProps<"input">, "value"> & { label: string; hint?: string; error?: string; value: string; onValue: (v: string) => void }) {
  return (
    <Labeled label={label} hint={hint} error={error}>
      {(id) => (
        <input
          id={id}
          spellCheck={false}
          aria-invalid={!!error}
          {...p}
          value={value}
          onChange={(e) => onValue(e.target.value)}
          className={clsx(fieldClass, className)}
        />
      )}
    </Labeled>
  );
}

export function NumberField({
  label,
  value,
  onValue,
  min,
  max,
  unit,
}: {
  label: string;
  value: number;
  onValue: (n: number) => void;
  min: number;
  max: number;
  unit?: string;
}) {
  return (
    <Labeled label={label}>
      {(id) => (
        <div className="relative">
          <input
            id={id}
            type="number"
            min={min}
            max={max}
            value={value}
            onChange={(e) => onValue(Math.max(min, Math.min(max, Number(e.target.value) || min)))}
            className={clsx(fieldClass, "num", unit && "pr-9")}
          />
          {unit && <span className="pointer-events-none absolute top-1.5 right-7 text-sm text-ink-2">{unit}</span>}
        </div>
      )}
    </Labeled>
  );
}

export function Choice<T extends string>({
  label,
  value,
  options,
  onValue,
}: {
  label: string;
  value: T;
  options: [T, string][];
  onValue: (v: T) => void;
}) {
  return (
    <S.Root items={options.map(([value, label]) => ({ value, label }))} value={value} onValueChange={(v) => v !== null && onValue(v as T)}>
      <div className="flex flex-col gap-1">
        <S.Label className="text-sm text-ink-2">{label}</S.Label>
        <S.Trigger className={clsx(fieldClass, "flex items-center justify-between gap-2 text-left")}>
          <S.Value className="truncate" />
          <S.Icon>
            <ChevronDown size={14} />
          </S.Icon>
        </S.Trigger>
      </div>
      <S.Portal>
        <S.Positioner sideOffset={4} className="z-50" alignItemWithTrigger={false}>
          <S.Popup className="pop max-h-72 min-w-[var(--anchor-width)] overflow-auto rounded-lg border border-edge bg-raised p-1 shadow-float outline-none">
            {options.map(([v, l]) => (
              <S.Item
                key={v}
                value={v}
                className="flex h-7 items-center gap-2 rounded pr-4 pl-2 outline-none data-highlighted:bg-bind data-highlighted:text-on-bind"
              >
                <span className="w-4">
                  <S.ItemIndicator>
                    <Check size={14} />
                  </S.ItemIndicator>
                </span>
                <S.ItemText>{l}</S.ItemText>
              </S.Item>
            ))}
          </S.Popup>
        </S.Positioner>
      </S.Portal>
    </S.Root>
  );
}

export function Range({
  label,
  value,
  min,
  max,
  step = 1,
  show,
  onValue,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  show?: (n: number) => string;
  onValue: (n: number) => void;
}) {
  return (
    <Sl.Root
      value={value}
      min={min}
      max={max}
      step={step}
      onValueChange={(v) => onValue(typeof v === "number" ? v : (v[0] ?? min))}
      className="flex flex-col gap-1"
    >
      <div className="flex justify-between text-sm text-ink-2">
        <Sl.Label>{label}</Sl.Label>
        <span className="num">{show ? show(value) : value}</span>
      </div>
      <Sl.Control className="flex h-5 items-center">
        <Sl.Track className="h-1 w-full rounded bg-edge-strong/50">
          <Sl.Indicator className="rounded bg-bind" />
          <Sl.Thumb className="size-3.5 rounded-full border-2 border-bind bg-raised has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-bind" />
        </Sl.Track>
      </Sl.Control>
    </Sl.Root>
  );
}

export function Toggle({
  label,
  hint,
  value,
  onValue,
  disabled,
}: {
  label: string;
  hint?: string;
  value: boolean;
  onValue: (v: boolean) => void;
  disabled?: boolean;
}) {
  return (
    // biome-ignore lint/a11y/noLabelWithoutControl: Switch.Root renders the input
    <label className="flex items-start justify-between gap-3 py-0.5">
      <span>
        {label}
        {hint && <span className="block text-sm text-ink-2">{hint}</span>}
      </span>
      <Sw.Root
        checked={value}
        onCheckedChange={onValue}
        disabled={disabled}
        className="mt-px flex h-[18px] w-8 shrink-0 items-center rounded-full border border-edge-strong bg-press p-0.5 transition-colors duration-150 data-checked:border-bind data-checked:bg-bind data-disabled:opacity-50"
      >
        <Sw.Thumb className="size-3 rounded-full bg-ink-2 transition-transform duration-150 data-checked:translate-x-3.5 data-checked:bg-on-bind" />
      </Sw.Root>
    </label>
  );
}

export function Segments<T extends string>({
  label,
  value,
  options,
  onValue,
}: {
  label: string;
  value: T;
  options: [T, string][];
  onValue: (v: T) => void;
}) {
  return (
    <fieldset aria-label={label} className="flex h-7 rounded border border-edge-strong/60 bg-raised p-0.5">
      {options.map(([v, l]) => (
        <button
          key={v}
          type="button"
          aria-pressed={v === value}
          onClick={() => onValue(v)}
          className={clsx(
            "h-[22px] flex-1 rounded-[3px] px-2.5 whitespace-nowrap transition-colors duration-100",
            v === value ? "bg-bind text-on-bind" : "hover:bg-hover active:bg-press",
          )}
        >
          {l}
        </button>
      ))}
    </fieldset>
  );
}

export const Kbd = ({ children }: { children: ReactNode }) => (
  <kbd className="num rounded border border-edge-strong/60 bg-chrome px-1.5 py-px font-sans text-xs text-ink-2">{children}</kbd>
);

export function Swatches({
  label,
  value,
  onValue,
  colors,
}: {
  label: string;
  value: [number, number, number];
  onValue: (c: [number, number, number]) => void;
  colors: [string, [number, number, number]][];
}) {
  const same = (a: number[], b: number[]) => a.every((x, i) => Math.abs(x - (b[i] ?? 0)) < 0.02);
  return (
    <fieldset aria-label={label} className="flex items-center gap-1">
      {colors.map(([name, c]) => (
        <Tip key={name} label={name}>
          <button
            type="button"
            aria-label={name}
            aria-pressed={same(c, value)}
            onClick={() => onValue(c)}
            className="grid size-6 place-items-center rounded-full border-2 border-transparent transition-colors hover:border-edge-strong aria-pressed:border-ink"
          >
            <span className="size-4 rounded-full border border-edge-strong" style={{ background: css(c) }} />
          </button>
        </Tip>
      ))}
    </fieldset>
  );
}
export const css = (c: [number, number, number], a = 1) => `rgb(${c.map((v) => Math.round(v * 255)).join(" ")} / ${a})`;
export const INKS: [string, [number, number, number]][] = [
  ["Black", [0.1, 0.1, 0.1]],
  ["Blue", [0.08, 0.24, 0.55]],
  ["Green", [0.1, 0.5, 0.35]],
  ["Red", [0.78, 0.16, 0.12]],
  ["Orange", [0.9, 0.5, 0.1]],
];
export const MARKERS: [string, [number, number, number]][] = [
  ["Yellow", [1, 0.84, 0.2]],
  ["Green", [0.5, 0.86, 0.5]],
  ["Blue", [0.5, 0.78, 1]],
  ["Pink", [1, 0.6, 0.75]],
  ["Orange", [1, 0.68, 0.35]],
];
