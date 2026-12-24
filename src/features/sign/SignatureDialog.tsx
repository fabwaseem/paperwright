// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useEffect, useRef, useState } from "react";
import { attempt } from "@/app/actions";
import { app, openDialog, toast } from "@/app/store";
import { Button, INKS, Segments, Swatches, TextField } from "@/components/ui/controls";
import { Dialog } from "@/components/ui/overlays";
import { pickSignature } from "@/features/viewer/usePen";
import { ipc, type Rgb, type SignatureArt } from "@/lib/ipc";
import { SignatureArtView, smooth } from "./SignatureArtView";

const [W, H] = [476, 180];
type Way = "draw" | "type" | "import";

/** Crop strokes to what was drawn, so the signature fills its box when placed. */
export function trim(strokes: [number, number][][], pen: number): SignatureArt {
  const all = strokes.flat();
  const [x0, y0] = [Math.min(...all.map((p) => p[0])) - pen, Math.min(...all.map((p) => p[1])) - pen];
  const [x1, y1] = [Math.max(...all.map((p) => p[0])) + pen, Math.max(...all.map((p) => p[1])) + pen];
  return {
    type: "drawn",
    w: Math.max(8, x1 - x0),
    h: Math.max(8, y1 - y0),
    pen,
    strokes: strokes.map((s) => s.map(([x, y]) => [x - x0, y - y0])),
  };
}

/** Redraw a picture small, turning near-white paper transparent. */
async function readPicture(f: File, lift: boolean): Promise<string> {
  const b = await createImageBitmap(f);
  const k = Math.min(1, 900 / Math.max(b.width, b.height));
  const c = document.createElement("canvas");
  c.width = Math.max(1, Math.round(b.width * k));
  c.height = Math.max(1, Math.round(b.height * k));
  const g = c.getContext("2d");
  if (!g) throw new Error("canvas");
  g.drawImage(b, 0, 0, c.width, c.height);
  if (lift) {
    const d = g.getImageData(0, 0, c.width, c.height);
    for (let i = 0; i < d.data.length; i += 4) {
      const light = Math.min(d.data[i] ?? 0, d.data[i + 1] ?? 0, d.data[i + 2] ?? 0);
      d.data[i + 3] = Math.min(d.data[i + 3] ?? 0, light > 225 ? 0 : light > 175 ? (225 - light) * 5.1 : 255);
    }
    g.putImageData(d, 0, 0);
  }
  return c.toDataURL("image/png").split(",")[1] ?? "";
}

export function SignatureDialog() {
  const [way, setWay] = useState<Way>("draw");
  const [strokes, setStrokes] = useState<[number, number][][]>([]);
  const [text, setText] = useState(app().settings.author ?? "");
  const [style, setStyle] = useState(0);
  const [file, setFile] = useState<File | null>(null);
  const [lift, setLift] = useState(true);
  const [data, setData] = useState("");
  const [color, setColor] = useState<Rgb>([0.08, 0.24, 0.55]);
  const [busy, setBusy] = useState(false);
  const live = useRef(false);
  const pick = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!file) return;
    readPicture(file, lift).then(setData, () =>
      toast({ tone: "error", title: "That picture could not be read.", body: "Use a PNG or JPEG file." }),
    );
  }, [file, lift]);
  const art: SignatureArt | null =
    way === "draw"
      ? strokes.length
        ? trim(strokes, 3)
        : null
      : way === "type"
        ? text.trim()
          ? { type: "typed", text: text.trim(), style }
          : null
        : data
          ? { type: "image", data }
          : null;
  const save = async () => {
    if (!art) return;
    setBusy(true);
    const list = await attempt(ipc.signatureAdd(art, color));
    setBusy(false);
    if (!list) return;
    openDialog(null);
    const s = list.toSorted((a, b) => b.id - a.id)[0];
    window.dispatchEvent(new CustomEvent("signatures", { detail: list }));
    if (s) pickSignature(s);
  };
  const at = (e: React.PointerEvent): [number, number] => {
    const b = e.currentTarget.getBoundingClientRect();
    return [Math.round((e.clientX - b.left) * 10) / 10, Math.round((e.clientY - b.top) * 10) / 10];
  };
  return (
    <Dialog
      title="New signature"
      text="This is a visual signature: a picture of your name. It is not a certificate and does not prove who signed."
      width={520}
      onClose={() => openDialog(null)}
      footer={
        <>
          <Button onClick={() => openDialog(null)}>Cancel</Button>
          <Button tone="main" disabled={!art} busy={busy} onClick={() => void save()}>
            Save and place
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <div className="flex items-center justify-between">
          <Segments
            label="How to sign"
            value={way}
            onValue={setWay}
            options={[
              ["draw", "Draw"],
              ["type", "Type"],
              ["import", "Import"],
            ]}
          />
          {way !== "import" && <Swatches label="Ink colour" value={color} onValue={setColor} colors={INKS.slice(0, 2)} />}
        </div>
        {way === "draw" && (
          <div className="relative">
            <svg
              width={W}
              height={H}
              className="touch-none rounded border border-edge-strong/60 bg-white"
              style={{ cursor: "crosshair" }}
              role="img"
              aria-label="Signature pad"
              onPointerDown={(e) => {
                e.currentTarget.setPointerCapture(e.pointerId);
                live.current = true;
                const p = at(e);
                setStrokes((s) => [...s, [p]]);
              }}
              onPointerMove={(e) => {
                if (!live.current) return;
                const p = at(e);
                setStrokes((s) => [...s.slice(0, -1), [...(s.at(-1) ?? []), p]]);
              }}
              onPointerUp={() => {
                live.current = false;
              }}
              onPointerCancel={() => {
                live.current = false;
              }}
            >
              <line x1="32" x2={W - 32} y1="132" y2="132" stroke="#b9c2be" />
              {strokes.map((s, i) => (
                <path
                  key={i}
                  d={smooth(s)}
                  fill="none"
                  stroke={`rgb(${color.map((c) => c * 255).join(" ")})`}
                  strokeWidth="3"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              ))}
            </svg>
            {strokes.length ? (
              <Button
                tone="quiet"
                className="absolute top-1.5 right-1.5 !text-neutral-800 hover:!bg-neutral-200"
                onClick={() => setStrokes([])}
              >
                Clear
              </Button>
            ) : (
              <p className="pointer-events-none absolute inset-x-0 bottom-3 text-center text-neutral-600">Sign above the line</p>
            )}
          </div>
        )}
        {way === "type" && (
          <>
            <TextField label="Your name" value={text} maxLength={60} onValue={setText} />
            <div role="radiogroup" aria-label="Handwriting" className="grid grid-cols-3 gap-2">
              {[0, 1, 2].map((n) => (
                <button
                  key={n}
                  type="button"
                  role="radio"
                  aria-checked={style === n}
                  aria-label={`Handwriting ${n + 1}`}
                  onClick={() => setStyle(n)}
                  className="h-20 overflow-hidden rounded border border-edge-strong/50 bg-white p-2 aria-checked:border-bind aria-checked:outline-1 aria-checked:outline-bind"
                >
                  <SignatureArtView
                    art={{ type: "typed", text: text.trim() || "Your name", style: n }}
                    color={text.trim() ? color : [0.45, 0.45, 0.45]}
                  />
                </button>
              ))}
            </div>
          </>
        )}
        {way === "import" && (
          <>
            <input
              ref={pick}
              type="file"
              accept="image/png,image/jpeg"
              className="hidden"
              onChange={(e) => setFile(e.target.files?.[0] ?? null)}
            />
            <button
              type="button"
              onClick={() => pick.current?.click()}
              className="grid h-[180px] place-items-center rounded border border-edge-strong/60 bg-white p-4 text-neutral-700 hover:border-bind"
            >
              {data ? (
                <img alt="Imported signature" src={`data:image/png;base64,${data}`} className="max-h-36 object-contain" />
              ) : (
                "Choose a photo or scan of your signature"
              )}
            </button>
            <label className="flex items-center gap-2">
              <input type="checkbox" checked={lift} onChange={(e) => setLift(e.target.checked)} className="size-4 accent-bind" />
              Remove the white paper behind it
            </label>
          </>
        )}
      </div>
    </Dialog>
  );
}
