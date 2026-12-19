import { invoke, isTauri } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { ApplicationStatus } from "../types/application";
import type { GameDiscovery } from "../types/application";

export function isDesktopRuntimeAvailable(): boolean {
  return isTauri();
}

export async function loadApplicationStatus(): Promise<ApplicationStatus> {
  if (!isTauri()) {
    throw new Error("The desktop runtime is unavailable in this browser session.");
  }

  return invoke<ApplicationStatus>("get_application_status");
}

export async function saveLanguage(language: "en" | "ru"): Promise<ApplicationStatus> {
  if (!isTauri()) {
    throw new Error("Language settings can only be saved in the desktop application.");
  }

  return invoke<ApplicationStatus>("set_language", { language });
}

export async function discoverGame(): Promise<GameDiscovery> {
  if (!isTauri()) {
    throw new Error("Game discovery requires the desktop application.");
  }
  return invoke<GameDiscovery>("detect_game");
}

export async function selectGameDirectory(): Promise<string | null> {
  if (!isTauri()) {
    throw new Error("Folder selection requires the desktop application.");
  }
  const selection = await open({
    directory: true,
    multiple: false,
    title: "Select Casualties: Unknown game folder",
  });
  return typeof selection === "string" ? selection : null;
}

export async function saveGameDirectory(path: string): Promise<ApplicationStatus> {
  if (!isTauri()) {
    throw new Error("Game installation settings require the desktop application.");
  }
  return invoke<ApplicationStatus>("set_game_path", { path });
}
