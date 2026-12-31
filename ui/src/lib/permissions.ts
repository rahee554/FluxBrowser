import type { PermissionKind } from "./types";
/** Everything a website can ask for: its icon, its name in Settings, and how the question says it. */
export const PERMISSIONS: [PermissionKind, string, string, string][] = [
  ["notifications", "bell", "Notifications", "Show notifications"],
  ["camera", "camera", "Camera", "Use your camera"],
  ["microphone", "mic", "Microphone", "Use your microphone"],
  ["location", "place", "Location", "Know your location"],
  ["clipboard", "copy", "Clipboard", "See what you copied"],
  ["downloads", "download", "Several downloads", "Download several files"],
  ["files", "edit", "Change files", "Change files on this computer"],
  ["windows", "layout", "Screens and windows", "Place windows on your screens"],
  ["fonts", "book", "Fonts", "See the fonts on this computer"],
  ["midi", "sliders", "MIDI devices", "Use your MIDI devices"],
];
/** Sites have these without a question; they can only be turned off. */
export const QUIET: [PermissionKind, string, string, string][] = [
  ["sensors", "rotate", "Motion sensors", "Use motion sensors"],
  ["autoplay", "play", "Sound that starts by itself", "Play sound by itself"],
];
const OTHER: [PermissionKind, string, string, string] = ["other", "info", "Other", "Use another feature"];
export const permission = (k: PermissionKind) => [...PERMISSIONS, ...QUIET].find((x) => x[0] === k) ?? OTHER;
