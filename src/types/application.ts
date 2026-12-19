export interface ApplicationStatus {
  appVersion: string;
  appDataDir: string;
  databaseReady: boolean;
  schemaVersion: number;
  language: "en" | "ru";
  gamePath: string | null;
  gamePathValid: boolean | null;
}

export interface GameInstallation {
  path: string;
  executablePath: string;
  libraryPath: string;
  buildId: string | null;
}

export interface GameDiscovery {
  steamFound: boolean;
  steamRoots: string[];
  installations: GameInstallation[];
  warnings: string[];
}

export type UnityRuntime = "mono" | "il2cpp" | "unknown" | "ambiguous";
export type ExecutableArchitecture = "x64" | "x86" | "arm64" | "unknown";

export interface RuntimeReport {
  runtime: UnityRuntime;
  architecture: ExecutableArchitecture;
  unityVersion: string | null;
  evidence: string[];
}

export interface LoaderProviderStatus {
  id: string;
  name: string;
  installed: boolean;
  managedByApp: boolean;
  version: string | null;
  valid: boolean;
  issues: string[];
}

export interface LoaderStatus {
  gameConfigured: boolean;
  gamePath: string | null;
  runtime: RuntimeReport | null;
  provider: LoaderProviderStatus;
  canInstall: boolean;
  canUninstall: boolean;
  logs: string[];
  error: string | null;
}

export interface LoaderInstallPlan {
  planId: string;
  providerId: string;
  version: string;
  archiveName: string;
  sha256: string;
  fileCount: number;
  unpackedBytes: number;
  files: string[];
  conflicts: string[];
  isUpdate: boolean;
}

export type RuntimeState =
  | { kind: "checking" }
  | { kind: "unavailable" }
  | { kind: "error"; message: string }
  | { kind: "connected"; status: ApplicationStatus };

export type PageId = "overview" | "mods" | "loaders" | "profiles" | "game" | "settings";
