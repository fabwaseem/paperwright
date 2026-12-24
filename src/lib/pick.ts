// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import * as real from "@tauri-apps/plugin-dialog";

/**
 * Windows file pickers. While developing, the end-to-end tests can queue answers,
 * because a page cannot operate a system dialog. Release builds drop that branch.
 */
type Answers = { __answers?: unknown[] };
const queued = () => (import.meta.env.DEV ? (window as unknown as Answers).__answers : undefined);

export const open = ((o?: real.OpenDialogOptions) =>
  queued()?.length ? Promise.resolve(queued()?.shift()) : real.open(o)) as typeof real.open;
export const save = ((o?: real.SaveDialogOptions) =>
  queued()?.length ? Promise.resolve(queued()?.shift()) : real.save(o)) as typeof real.save;
