// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { Plus, Trash2, Type } from "lucide-react";
import { useEffect, useState } from "react";
import { attempt, edit, goTo, setTool } from "@/app/actions";
import { useFields } from "@/app/query";
import { openDialog, toast, useApp, useView } from "@/app/store";
import { Button, IconButton } from "@/components/ui/controls";
import { SignatureArtView } from "@/features/sign/SignatureArtView";
import { pickSignature } from "@/features/viewer/usePen";
import { type DocState, ipc, type SavedSignature } from "@/lib/ipc";
import { Part } from "./RightPanel";

export function FillPanel({ doc }: { doc: DocState }) {
  const [list, setList] = useState<SavedSignature[] | null>(null);
  const { data } = useFields(doc.key, doc.rev);
  const v = useView(doc.key);
  const signing = useApp((s) => s.signing);
  useEffect(() => {
    void attempt(ipc.signatures()).then((s) => setList(s ?? []));
    const on = (e: Event) => setList((e as CustomEvent<SavedSignature[]>).detail);
    window.addEventListener("signatures", on);
    return () => window.removeEventListener("signatures", on);
  }, []);
  const fields = data?.fields.filter((f) => f.kind !== "button" && f.kind !== "signature" && !f.readOnly) ?? [];
  const empty = fields.filter((f) => !f.value || (f.kind === "checkbox" ? false : f.value === "Off"));
  const next = () => {
    const f = empty[0] ?? fields[0];
    const w = f?.widgets[0];
    if (!f || !w) return;
    goTo(w.page, w.rect);
    setTimeout(
      () => document.querySelector<HTMLElement>(`[data-field="${CSS.escape(f.name)}"] :is(input,textarea,select,button)`)?.focus(),
      120,
    );
  };
  return (
    <div className="flex-1 overflow-auto">
      <Part title="Form">
        {fields.length ? (
          <>
            <p className="num text-ink-2">
              {empty.length
                ? `${empty.length} of ${fields.length} fields ${empty.length === 1 ? "is" : "are"} still empty.`
                : `All ${fields.length} fields are filled.`}
            </p>
            <Button disabled={!empty.length} onClick={next}>
              Go to the next empty field
            </Button>
          </>
        ) : data?.xfa ? (
          <p className="text-ink-2">
            This form uses XFA, an old Adobe format that only Adobe Acrobat can fill. You can still place text boxes on it.
          </p>
        ) : (
          <p className="text-ink-2">This PDF has no form fields. Use text boxes to write on it.</p>
        )}
        <Button icon={Type} disabled={!doc.canAnnotate} aria-pressed={v.tool === "text"} onClick={() => setTool("text")}>
          Add a text box
        </Button>
      </Part>
      <Part
        title="Visual signature"
        aside={<IconButton icon={Plus} label="New signature" size={26} onClick={() => openDialog({ type: "signature" })} />}
      >
        {signing ? (
          <p className="text-ink-2">Click on the page to place it. Esc to cancel.</p>
        ) : (
          <p className="text-ink-2">
            {list?.length ? "Pick one, then click on the page." : "Draw, type or import your signature once, then place it anywhere."}
          </p>
        )}
        {list?.map((s) => (
          <div key={s.id} className="group relative">
            <button
              type="button"
              aria-label={s.art.type === "typed" ? `Place this signature: ${s.art.text}` : "Place this signature"}
              aria-pressed={signing?.art === s.art}
              disabled={!doc.canFill}
              onClick={() => pickSignature(s)}
              className="block h-20 w-full rounded border border-edge-strong/50 bg-white p-3 transition-colors hover:border-bind aria-pressed:border-bind aria-pressed:outline-1 aria-pressed:outline-bind"
            >
              <SignatureArtView art={s.art} color={s.color} />
            </button>
            <button
              type="button"
              aria-label="Delete this saved signature"
              onClick={async () => {
                const l = await attempt(ipc.signatureDelete(s.id));
                if (!l) return;
                setList(l);
                toast({
                  tone: "info",
                  title: "Signature removed from this list",
                  body: "Signatures already placed stay in their documents.",
                  action: { label: "Undo", run: () => void attempt(ipc.signatureAdd(s.art, s.color)).then((x) => x && setList(x)) },
                });
              }}
              className="absolute top-1 right-1 grid size-6 place-items-center rounded text-neutral-700 opacity-0 group-hover:opacity-100 hover:bg-neutral-200 focus-visible:opacity-100"
            >
              <Trash2 size={14} />
            </button>
          </div>
        ))}
        {!list?.length && (
          <Button tone="main" disabled={!doc.canFill} onClick={() => openDialog({ type: "signature" })}>
            Create a signature
          </Button>
        )}
        <p className="text-sm text-ink-2">A visual signature is a picture of your name, not a certificate-based one.</p>
      </Part>
      <Part title="Finish">
        <p className="text-ink-2">
          Flattening turns answers and signatures into ordinary page content, so nobody can edit them in a PDF reader.
        </p>
        <Button disabled={!doc.canFill || !fields.length} onClick={() => void edit(ipc.flatten(doc.key, "forms"))}>
          Flatten form fields
        </Button>
        <Button disabled={!doc.canFill} onClick={() => void edit(ipc.flatten(doc.key, "everything"))}>
          Flatten everything
        </Button>
      </Part>
    </div>
  );
}
