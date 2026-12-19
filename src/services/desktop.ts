import { invoke, isTauri } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { ApplicationStatus, DeploymentResult, FeaturedModRelease, GameDiscovery, LoaderInstallPlan, LoaderProviderStatus, LoaderStatus, ModImportPlan, ModWorkspace } from "../types/application";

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

export async function chooseModArchive(): Promise<string | null> {
  if (!isTauri()) {
    throw new Error("Archive selection requires the desktop application.");
  }
  const selection = await open({
    multiple: false,
    directory: false,
    title: "Select a mod ZIP archive",
    filters: [{ name: "ZIP archive", extensions: ["zip"] }],
  });
  return typeof selection === "string" ? selection : null;
}

export async function loadModWorkspace(profileId?: string): Promise<ModWorkspace> {
  if (!isTauri()) {
    throw new Error("Mod management requires the desktop application.");
  }
  return invoke<ModWorkspace>("get_mod_workspace", { selectedProfileId: profileId ?? null });
}

export async function getFeaturedModRelease(): Promise<FeaturedModRelease> {
  if (!isTauri()) {
    throw new Error("The featured mod catalogue requires the desktop application.");
  }
  return invoke<FeaturedModRelease>("get_featured_mod_release");
}

export async function installFeaturedMod(input: {
  profileId: string;
  expectedTag: string;
  expectedSha256: string;
}): Promise<ModWorkspace> {
  if (!isTauri()) {
    throw new Error("Mod downloads require the desktop application.");
  }
  return invoke<ModWorkspace>("install_featured_mod", input);
}

export async function prepareModImport(archivePath: string): Promise<ModImportPlan> {
  if (!isTauri()) {
    throw new Error("Mod archive inspection requires the desktop application.");
  }
  return invoke<ModImportPlan>("prepare_mod_import", { archivePath });
}

export async function installModImport(input: {
  planId: string;
  profileId: string;
  name: string;
  version: string | null;
  author: string | null;
  description: string;
}): Promise<ModWorkspace> {
  if (!isTauri()) {
    throw new Error("Mod import requires the desktop application.");
  }
  return invoke<ModWorkspace>("install_mod_import", input);
}

export async function setModEnabled(profileId: string, modId: string, enabled: boolean): Promise<ModWorkspace> {
  if (!isTauri()) {
    throw new Error("Mod profile changes require the desktop application.");
  }
  return invoke<ModWorkspace>("set_mod_enabled", { profileId, modId, enabled });
}

export async function removeMod(modId: string, selectedProfileId: string): Promise<ModWorkspace> {
  if (!isTauri()) {
    throw new Error("Mod removal requires the desktop application.");
  }
  return invoke<ModWorkspace>("remove_mod", { modId, selectedProfileId });
}

export async function createProfile(input: {
  name: string;
  description: string;
  copyFromProfileId: string | null;
}): Promise<ModWorkspace> {
  if (!isTauri()) {
    throw new Error("Profile management requires the desktop application.");
  }
  return invoke<ModWorkspace>("create_profile", input);
}

export async function updateProfile(input: {
  profileId: string;
  name: string;
  description: string;
}): Promise<ModWorkspace> {
  if (!isTauri()) {
    throw new Error("Profile management requires the desktop application.");
  }
  return invoke<ModWorkspace>("update_profile", input);
}

export async function activateProfile(profileId: string): Promise<ModWorkspace> {
  if (!isTauri()) {
    throw new Error("Profile management requires the desktop application.");
  }
  return invoke<ModWorkspace>("activate_profile", { profileId });
}

export async function deleteProfile(profileId: string): Promise<ModWorkspace> {
  if (!isTauri()) {
    throw new Error("Profile management requires the desktop application.");
  }
  return invoke<ModWorkspace>("delete_profile", { profileId });
}

export async function applyActiveProfile(profileId: string): Promise<DeploymentResult> {
  if (!isTauri()) {
    throw new Error("Applying a mod profile requires the desktop application.");
  }
  return invoke<DeploymentResult>("apply_active_profile", { profileId });
}
