// Device presets (docs/IPC.md "Emulation"). Rust owns the real values; these drive the picker and the mock.
export interface Preset { id: string; label: string; width: number; height: number; dpr: number; mobile: boolean }
export const EMU_PRESETS: Preset[] = [
  { id: "iphone-15", label: "iPhone 15", width: 393, height: 852, dpr: 3, mobile: true },
  { id: "iphone-se", label: "iPhone SE", width: 375, height: 667, dpr: 2, mobile: true },
  { id: "pixel-8", label: "Pixel 8", width: 412, height: 915, dpr: 2.625, mobile: true },
  { id: "galaxy-s23", label: "Galaxy S23", width: 360, height: 780, dpr: 3, mobile: true },
  { id: "ipad-air", label: "iPad Air", width: 820, height: 1180, dpr: 2, mobile: true },
  { id: "ipad-pro", label: "iPad Pro", width: 1024, height: 1366, dpr: 2, mobile: true },
  { id: "laptop-1366", label: "Laptop 1366", width: 1366, height: 768, dpr: 1, mobile: false },
  { id: "desktop-1920", label: "Desktop 1920", width: 1920, height: 1080, dpr: 1, mobile: false },
  { id: "4k", label: "4K", width: 3840, height: 2160, dpr: 1, mobile: false },
];
