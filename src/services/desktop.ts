import { invoke, isTauri } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { ApplicationStatus, GameDiscovery, LoaderInstallPlan, LoaderProviderStatus, LoaderStatus } from "../types/application";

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

export async function loadLoaderStatus(): Promise<LoaderStatus> {
  if (!isTauri()) {
    throw new Error("Loader detection requires the desktop application.");
  }
  return invoke<LoaderStatus>("get_loader_status");
}

export async function prepareBepInExInstall(): Promise<LoaderInstallPlan> {
  if (!isTauri()) {
    throw new Error("Loader installation requires the desktop application.");
  }
  return invoke<LoaderInstallPlan>("prepare_bepinex_install");
}

export async function installBepInEx(planId: string): Promise<LoaderProviderStatus> {
  if (!isTauri()) {
    throw new Error("Loader installation requires the desktop application.");
  }
  return invoke<LoaderProviderStatus>("install_bepinex", { planId });
}

export async function uninstallBepInEx(): Promise<LoaderProviderStatus> {
  if (!isTauri()) {
    throw new Error("Loader removal requires the desktop application.");
  }
  return invoke<LoaderProviderStatus>("uninstall_bepinex");
}
