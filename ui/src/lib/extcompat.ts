import type { ExtCompat } from "./types";

export const COMPAT: Record<ExtCompat, string> = {
  full: "Works in Flux",
  partial: "Some features may not work",
  limited: "May not work",
};
