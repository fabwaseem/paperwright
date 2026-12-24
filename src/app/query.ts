// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { keepPreviousData, QueryClient, useQuery } from "@tanstack/react-query";
import { type Annot, ipc } from "@/lib/ipc";

export const queries = new QueryClient({
  defaultOptions: {
    queries: { retry: false, staleTime: Number.POSITIVE_INFINITY, gcTime: 60_000, refetchOnWindowFocus: false, networkMode: "always" },
  },
});

// Every key holds the revision, so an edit can never show stale data.
export const useLayer = (key: number, rev: number, page: number) =>
  useQuery({ queryKey: ["doc", key, "layer", page, rev], queryFn: () => ipc.layer(key, page), placeholderData: keepPreviousData });
export const useAnnots = (key: number, rev: number, page: number) =>
  useQuery({ queryKey: ["doc", key, "annots", page, rev], queryFn: () => ipc.annots(key, page), placeholderData: keepPreviousData });
export const cachedAnnots = (key: number, rev: number, page: number) => queries.getQueryData<Annot[]>(["doc", key, "annots", page, rev]);
/**
 * After an edit that leaves pages where they are, what is known about them still holds until the
 * new answers arrive. Without this, a quick click or drawing in between would hit nothing.
 */
export function carry(key: number, from: number, to: number) {
  for (const kind of ["annots", "layer"])
    for (const [k, data] of queries.getQueriesData({ queryKey: ["doc", key, kind] })) {
      const next = ["doc", key, kind, k[3], to];
      if (k[4] === from && data && !queries.getQueryData(next)) queries.setQueryData(next, data);
    }
}
export const useAllAnnots = (key: number, rev: number) =>
  useQuery({ queryKey: ["doc", key, "all", rev], queryFn: () => ipc.allAnnots(key), placeholderData: keepPreviousData });
export const useFields = (key: number, rev: number) =>
  useQuery({ queryKey: ["doc", key, "fields", rev], queryFn: () => ipc.fields(key), placeholderData: keepPreviousData });
export const useLines = (key: number, rev: number, page: number, enabled: boolean) =>
  useQuery({ queryKey: ["doc", key, "lines", page, rev], queryFn: () => ipc.lines(key, page), enabled });
export const useOutline = (key: number, rev: number) =>
  useQuery({ queryKey: ["doc", key, "outline", rev], queryFn: () => ipc.outline(key), placeholderData: keepPreviousData });
