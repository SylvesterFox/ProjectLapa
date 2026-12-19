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

export type RuntimeState =
  | { kind: "checking" }
  | { kind: "unavailable" }
  | { kind: "error"; message: string }
  | { kind: "connected"; status: ApplicationStatus };

export type PageId = "overview" | "mods" | "loaders" | "profiles" | "game" | "settings";
