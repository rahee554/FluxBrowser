import type { Cmd } from "./types";

// Mock backend only matters in a plain browser; keep it out of the main chunk (lazy, order preserved).
let impl: Promise<typeof import("./mock.impl")> | undefined;
export function mockHandle(c: Cmd): void {
  impl ??= import("./mock.impl");
  impl.then((m) => m.mockHandle(c));
}
