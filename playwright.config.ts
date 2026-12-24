// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { defineConfig } from "@playwright/test";

/** The tests attach to the running desktop app (see README, "Test the real app"). */
export default defineConfig({
  testDir: "e2e",
  timeout: 45_000,
  maxFailures: 0,
  expect: { timeout: 5_000 },
  workers: 1,
  fullyParallel: false,
  reporter: [["list"]],
  outputDir: ".fixtures/e2e-output",
});
