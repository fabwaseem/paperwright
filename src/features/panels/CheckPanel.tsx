// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useQuery } from "@tanstack/react-query";
import { CircleAlert, CircleCheck, Info } from "lucide-react";
import { type ReactNode, useState } from "react";
import { edit, goTo, setMarks, setMode } from "@/app/actions";
import { set, toast, useView } from "@/app/store";
import { Button } from "@/components/ui/controls";
import { type Findings, ipc, type Progress } from "@/lib/ipc";
import { kinds } from "./RedactPanel";
import { Frame, type P } from "./ToolsPanel";

const n = (x: number, one: string, many = `${one}s`) => `${x.toLocaleString()} ${x === 1 ? one : many}`;
const pages = (p: number[]) => {
  const u = [...new Set(p)].map((x) => x + 1);
  return u.length === 1 ? `Page ${u[0]}` : `Pages ${u.slice(0, 8).join(", ")}${u.length > 8 ? ` and ${u.length - 8} more` : ""}`;
};
const whys = {
  covered: "under a dark box",
  blank: "in the colour of the page",
  outside: "outside the page edge",
} as const;

/** What a sender should act on, and what is only good to know. */
export function sort(f: Findings) {
  const serious = [f.unseenCount, f.versions.lost, f.files.length, f.hiddenComments, f.layers, f.places].filter(Boolean).length;
  const details = f.details.length + Number(f.xmp);
  const minor = [
    details,
    f.versions.count && !f.versions.lost,
    f.comments - f.hiddenComments,
    f.photos - f.places,
    f.scripts,
    f.scans.length,
    f.visible.length,
  ].filter(Boolean).length;
  return { serious, minor, removable: !!(details || f.versions.count || f.files.length || f.scripts || f.photos) };
}

function Item({ serious, title, children, action }: { serious?: boolean; title: string; children?: ReactNode; action?: ReactNode }) {
  const Icon = serious ? CircleAlert : Info;
  return (
    <li className="flex gap-2.5 border-t border-edge py-3">
      <Icon
        size={16}
        className={serious ? "mt-0.5 shrink-0 text-cut" : "mt-0.5 shrink-0 text-ink-2"}
        aria-label={serious ? "Fix this" : "Good to know"}
      />
      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
        <h3 className="font-semibold">{title}</h3>
        {children}
        {action && <div>{action}</div>}
      </div>
    </li>
  );
}

export function CheckTool({ doc, back }: P) {
  const { marks } = useView(doc.key);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [all, setAll] = useState(false);
  const { data, error, isFetching, refetch } = useQuery({
    queryKey: ["doc", doc.key, "check", doc.rev],
    queryFn: ({ signal }) => {
      const job = crypto.randomUUID();
      signal.addEventListener("abort", () => void ipc.stop(job));
      return ipc.inspect(doc.key, job, setProgress);
    },
    retry: false,
  });
  const s = data && sort(data);
  const markUnseen = () => {
    if (!data) return;
    setMarks(doc.key, [...marks, ...data.unseen.flatMap((u) => u.regions)]);
    setMode("redact");
    toast({
      tone: "info",
      title: `Marked ${n(data.unseen.length, "hidden text")}`,
      body: "Save a redacted copy to remove them for good.",
    });
  };
  const shown = all ? data?.unseen : data?.unseen.slice(0, 5);
  return (
    <Frame
      title="Check before sending"
      back={back}
      action={
        <Button
          tone="main"
          disabled={!s?.removable || !doc.canModify}
          onClick={() =>
            void edit(ipc.sanitize(doc.key)).then(
              (d) =>
                d &&
                toast({ tone: "ok", title: "Hidden details removed", body: "Save to keep the change. Earlier versions go when you save." }),
            )
          }
        >
          Remove hidden details
        </Button>
      }
    >
      {isFetching && !data ? (
        <div role="status">
          <p className="font-semibold">Comparing what can be read with what can be seen</p>
          <p className="num mt-1 text-ink-2">{progress?.note || "Starting"}</p>
          <div className="mt-2 h-1 overflow-hidden rounded bg-edge">
            <div
              className="h-full bg-bind"
              style={{ width: `${progress?.total ? Math.round((progress.done / progress.total) * 100) : 0}%` }}
            />
          </div>
        </div>
      ) : error ? (
        <div role="alert">
          <p className="font-semibold">The check could not finish.</p>
          <p className="mt-1 text-ink-2">{error.message}</p>
          <Button className="mt-2" onClick={() => void refetch()}>
            Try again
          </Button>
        </div>
      ) : (
        data &&
        s && (
          <>
            <div role="status" className="flex gap-2.5">
              {s.serious ? (
                <CircleAlert size={20} className="mt-px shrink-0 text-cut" />
              ) : (
                <CircleCheck size={20} className="mt-px shrink-0 text-bind" />
              )}
              <div>
                <p className="text-lg leading-tight font-semibold">
                  {s.serious ? `${n(s.serious, "problem")} to fix before you send this` : "No hidden text was found"}
                </p>
                <p className="mt-1 text-ink-2">
                  {s.serious
                    ? "Whoever gets this file can read what is listed here."
                    : s.minor
                      ? "Some things are still good to know."
                      : "No history, attachments or file details either."}
                </p>
              </div>
            </div>
            <ul className="selectable flex flex-col">
              {data.unseenCount > 0 && (
                <Item
                  serious
                  title={`${n(data.unseenCount, "piece")} of text can be copied but not seen`}
                  action={
                    <Button disabled={!doc.canModify} onClick={markUnseen}>
                      Mark for redaction
                    </Button>
                  }
                >
                  <ul className="flex flex-col">
                    {shown?.map((u, i) => (
                      <li key={i}>
                        <button
                          type="button"
                          className="-mx-1.5 w-[calc(100%+12px)] rounded px-1.5 py-1 text-left hover:bg-hover"
                          onClick={() => u.regions[0] && goTo(u.regions[0].page, u.regions[0].rect)}
                        >
                          <span className="block truncate font-medium" title={u.text}>
                            “{u.text}”
                          </span>
                          <span className="num block text-sm text-ink-2">
                            Page {(u.regions[0]?.page ?? 0) + 1}, {whys[u.why]}
                          </span>
                        </button>
                      </li>
                    ))}
                  </ul>
                  {data.unseen.length > 5 && (
                    <button type="button" className="self-start underline underline-offset-2" onClick={() => setAll(!all)}>
                      {all ? "Show fewer" : `Show all ${data.unseen.length}`}
                    </button>
                  )}
                </Item>
              )}
              {data.versions.count > 0 && (
                <Item serious={data.versions.lost > 0} title={`${n(data.versions.count, "earlier version")} still inside`}>
                  {data.versions.lost > 0 ? (
                    <>
                      <p className="text-ink-2">{n(data.versions.lost, "line")} that you no longer see can be brought back, such as:</p>
                      <ul className="flex flex-col gap-0.5">
                        {data.versions.samples.map((t) => (
                          <li key={t} className="truncate font-medium" title={t}>
                            “{t}”
                          </li>
                        ))}
                      </ul>
                    </>
                  ) : (
                    <p className="text-ink-2">Their text is the same as now. They go when you remove hidden details and save.</p>
                  )}
                </Item>
              )}
              {data.files.length > 0 && (
                <Item serious title={n(data.files.length, "attached file")}>
                  <p className="break-words">{data.files.join(", ")}</p>
                </Item>
              )}
              {data.places > 0 && (
                <Item
                  serious
                  title={`${n(data.places, "photo")} ${data.places === 1 ? "says" : "say"} where ${data.places === 1 ? "it was" : "they were"} taken`}
                />
              )}
              {data.hiddenComments > 0 && (
                <Item serious title={n(data.hiddenComments, "comment that is not shown", "comments that are not shown")}>
                  <p className="text-ink-2">Other programs can show them.</p>
                </Item>
              )}
              {data.layers > 0 && (
                <Item serious title={`${n(data.layers, "layer")} switched off`}>
                  <p className="text-ink-2">A reader can switch them on. Text in them is listed above as hidden.</p>
                </Item>
              )}
              {(data.details.length > 0 || data.xmp) && (
                <Item title="Details about the file">
                  <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5">
                    {data.details.map(([k, v]) => (
                      <div key={k} className="contents">
                        <dt className="text-ink-2">{k}</dt>
                        <dd className="min-w-0 break-words">{v}</dd>
                      </div>
                    ))}
                  </dl>
                  {!data.details.length && <p className="text-ink-2">Stored as extended properties (XMP).</p>}
                </Item>
              )}
              {data.photos > data.places && <Item title={`${n(data.photos - data.places, "photo")} with camera details`} />}
              {data.scripts > 0 && <Item title={n(data.scripts, "script")} />}
              {data.comments > data.hiddenComments && (
                <Item
                  title={n(data.comments - data.hiddenComments, "comment")}
                  action={<Button onClick={() => set({ leftOpen: true, leftTab: "comments" })}>Show comments</Button>}
                />
              )}
              {data.visible.length > 0 && (
                <Item title="Personal details in plain sight" action={<Button onClick={() => setMode("redact")}>Go to Redact</Button>}>
                  <ul className="num">
                    {data.visible.map((v) => (
                      <li key={v.kind}>
                        {kinds.find((k) => k[0] === v.kind)?.[1]}: {v.count} on {n(v.pages, "page")}
                      </li>
                    ))}
                  </ul>
                </Item>
              )}
              {data.scans.length > 0 && (
                <Item title={`${n(data.scans.length, "page")} could not be read`}>
                  <p className="num text-ink-2">{pages(data.scans)}: a picture without text. Read it yourself.</p>
                </Item>
              )}
            </ul>
            <p className="text-sm text-ink-2">
              This compares the text in the file with the page as it looks. It cannot judge what your readers should know, so read the pages
              too.
            </p>
          </>
        )
      )}
    </Frame>
  );
}
