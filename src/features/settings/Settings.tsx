// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { ReactNode } from "react";
import { attempt, inFolder, saveSetting } from "@/app/actions";
import { openDialog, toast, useApp } from "@/app/store";
import { Button, Segments, TextField, Toggle } from "@/components/ui/controls";
import { Dialog } from "@/components/ui/overlays";
import { LanguageChoice } from "@/features/panels/ToolsPanel";
import { ipc } from "@/lib/ipc";
import { save as pickSave } from "@/lib/pick";

export type Theme = "system" | "light" | "dark";
export function applyTheme(t: string | undefined) {
  const dark = t === "dark" || (t !== "light" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  void getCurrentWindow()
    .setBackgroundColor(dark ? "#1d2321" : "#d5dad8")
    .catch(() => {});
}

const Row = ({ title, text, children }: { title: string; text?: string; children: ReactNode }) => (
  <div className="flex items-center justify-between gap-6 border-t border-edge py-3 first:border-0">
    <div className="min-w-0">
      <h3 className="font-medium">{title}</h3>
      {text && <p className="selectable text-sm break-words text-ink-2">{text}</p>}
    </div>
    <div className="w-56 shrink-0">{children}</div>
  </div>
);

const TextButton = (p: { title: string; onClick: () => void; children: ReactNode }) => (
  <button type="button" className="rounded underline underline-offset-2 hover:text-ink" {...p} />
);
const Link = ({ url, children }: { url: string; children: ReactNode }) => (
  <TextButton title={url} onClick={() => void attempt(ipc.openLink(url))}>
    {children}
  </TextButton>
);

export function Settings() {
  const s = useApp((x) => x.settings);
  const { version, dataDir, able } = useApp();
  return (
    <Dialog title="Settings" width={600} onClose={() => openDialog(null)}>
      <div className="pb-3">
        <Row title="Appearance">
          <Segments<Theme>
            label="Appearance"
            value={(s.theme as Theme) ?? "system"}
            onValue={(t) => {
              saveSetting("theme", t);
              applyTheme(t);
            }}
            options={[
              ["system", "System"],
              ["light", "Light"],
              ["dark", "Dark"],
            ]}
          />
        </Row>
        <Row title="Interface size" text="Makes every button and all text larger. Pages keep their own zoom.">
          <Segments
            label="Interface size"
            value={s.size ?? "100"}
            onValue={(v) => {
              saveSetting("size", v);
              void attempt(ipc.interfaceSize(Number(v)));
            }}
            options={[
              ["100", "100%"],
              ["115", "115%"],
              ["130", "130%"],
              ["150", "150%"],
            ]}
          />
        </Row>
        <Row title="Your name" text="Shown on comments you add. Leave it empty to stay anonymous.">
          <TextField label="Name" value={s.author ?? ""} maxLength={80} onValue={(v) => saveSetting("author", v)} />
        </Row>
        {able.ocr && (
          <Row title="Text recognition" text="Uses the languages installed in Windows.">
            <LanguageChoice />
          </Row>
        )}
        {!able.print && (
          <Row
            title="Not on this system yet"
            text="Printing and recognising text in scans work on Windows only for now. Pages that are pictures are named, so you can read them yourself."
          >
            {null}
          </Row>
        )}
        <Row title="Keep unsaved work" text="Holds a copy of your changes on this computer until you save or close, in case of a crash.">
          <Toggle label="Keep copies" value={s.recovery !== "off"} onValue={(on) => saveSetting("recovery", on ? "on" : "off")} />
        </Row>
        <Row title="Your data" text={dataDir}>
          <div className="flex gap-2">
            <Button className="flex-1" onClick={() => void attempt(ipc.showDataFolder())}>
              Show
            </Button>
            <Button
              className="flex-1"
              onClick={async () => {
                const p = await attempt(
                  pickSave({ filters: [{ name: "JSON", extensions: ["json"] }], defaultPath: "paperwright-data.json" }),
                );
                if (!p) return;
                await attempt(
                  ipc
                    .exportData(p)
                    .then(() => toast({ tone: "ok", title: "Exported your settings, recent files and signatures", action: inFolder(p) })),
                );
              }}
            >
              Export…
            </Button>
          </div>
        </Row>
        <Row
          title={`Paperwright ${version}`}
          text="Works offline. It never connects to the internet by itself, so it does not check for updates."
        >
          <Button className="w-full" onClick={() => openDialog({ type: "shortcuts" })}>
            Keyboard shortcuts
          </Button>
        </Row>
      </div>
      <p className="border-t border-edge pt-3 text-sm text-ink-2">
        Made by <Link url="https://fabwaseem.com/">Waseem Anjum</Link>. Free and open source under the{" "}
        <Link url="https://www.gnu.org/licenses/agpl-3.0.html">GNU AGPL, version 3</Link>. See the{" "}
        <Link url="https://github.com/fabwaseem/paperwright">source code</Link> or the{" "}
        <TextButton title="Opens the folder with the licence texts" onClick={() => void attempt(ipc.showLicences())}>
          licences of the parts it is built with
        </TextButton>
        .
      </p>
    </Dialog>
  );
}
