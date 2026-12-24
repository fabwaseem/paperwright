#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
# Fetch the PDF engine for this system. Its address and SHA-256 are pinned in tools/pdfium.mjs.
set -euo pipefail
node tools/pdfium.mjs
