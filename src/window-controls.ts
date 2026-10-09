import { invoke, isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";

export async function toggleFullscreen() {
  if (!isTauri()) throw new Error("Fullscreen is available in the Windows app.");
  const window = getCurrentWindow();
  await window.setFullscreen(!(await window.isFullscreen()));
}
export async function exitFullscreen() {
  if (!isTauri()) return;
  const window = getCurrentWindow();
  if (await window.isFullscreen()) await window.setFullscreen(false);
}
export async function setMiniWindow(enabled: boolean) {
  return isTauri() ? invoke<boolean>("mini_player", { enabled }) : enabled;
}
export function dragWindow() {
  if (isTauri()) void getCurrentWindow().startDragging();
}
