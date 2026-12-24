// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { Tooltip } from "@base-ui/react/tooltip";
import { QueryClientProvider } from "@tanstack/react-query";
import { MotionConfig } from "motion/react";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "@/app/App";
import { queries } from "@/app/query";
import "./styles/app.css";

const root = document.getElementById("root");
if (root)
  createRoot(root).render(
    <StrictMode>
      <QueryClientProvider client={queries}>
        <MotionConfig reducedMotion="user">
          <Tooltip.Provider delay={450}>
            <App />
          </Tooltip.Provider>
        </MotionConfig>
      </QueryClientProvider>
    </StrictMode>,
  );
