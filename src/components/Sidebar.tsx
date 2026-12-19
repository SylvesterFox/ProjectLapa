import {
  Cpu,
  Disc3,
  Download,
  Gamepad2,
  LayoutDashboard,
  PackageOpen,
  Settings2,
  SlidersHorizontal,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import type { LoaderStatus, ModWorkspace, PageId, RuntimeState } from "../types/application";
import type { TranslationKey } from "../i18n/translations";

interface SidebarProps {
  activePage: PageId;
  runtime: RuntimeState;
  loaderStatus: LoaderStatus | null;
  modWorkspace: ModWorkspace | null;
  label: (key: TranslationKey) => string;
  onNavigate: (page: PageId) => void;
}

const navigation: { id: PageId; label: TranslationKey; icon: LucideIcon }[] = [
  { id: "overview", label: "navOverview", icon: LayoutDashboard },
  { id: "mods", label: "navMods", icon: PackageOpen },
  { id: "downloads", label: "navDownloads", icon: Download },
  { id: "loaders", label: "navLoaders", icon: Cpu },
  { id: "profiles", label: "navProfiles", icon: SlidersHorizontal },
  { id: "game", label: "navGame", icon: Gamepad2 },
  { id: "settings", label: "navSettings", icon: Settings2 },
];

function connectionLabel(runtime: RuntimeState, label: SidebarProps["label"]): string {
  if (runtime.kind === "checking") return label("statusChecking");
  if (runtime.kind === "unavailable") return label("statusOffline");
  if (runtime.kind === "error") return label("statusError");
  return runtime.status.databaseReady ? label("statusReady") : label("statusWaiting");
}

export function Sidebar({ activePage, runtime, loaderStatus, modWorkspace, label, onNavigate }: SidebarProps) {
  const isConnected = runtime.kind === "connected" && runtime.status.databaseReady;
  const gameState = runtime.kind === "connected"
    ? runtime.status.gamePath
      ? label(runtime.status.gamePathValid ? "gameVerified" : "gamePathInvalid")
      : label("statusUnconfigured")
    : label("statusNotScanned");
  const loaderState = !loaderStatus
    ? label("statusNotScanned")
    : !loaderStatus.gameConfigured
      ? label("loaderNeedsGame")
      : loaderStatus.provider.installed
        ? loaderStatus.provider.valid
          ? loaderStatus.provider.version ?? label("loaderInstalled")
          : label("loaderBroken")
        : label("loaderAbsent");

  return (
    <aside className="sidebar">
      <div className="brand-lockup">
        <div className="brand-mark" aria-hidden="true">
          <span />
          <span />
          <span />
          <span />
        </div>
        <div className="brand-copy">
          <div className="brand-title">UNKNOWN<span>/CU</span></div>
          <div className="brand-caption">{label("sidebarControl")}</div>
        </div>
      </div>

      <div className="sidebar-section-label">{label("sidebarSubsystems")}</div>
      <nav className="primary-nav" aria-label={label("sidebarSubsystems")}>
        {navigation.map(({ id, label: itemLabel, icon: Icon }, index) => (
          <button
            className={`nav-item${activePage === id ? " is-active" : ""}`}
            key={id}
            onClick={() => onNavigate(id)}
            type="button"
            aria-current={activePage === id ? "page" : undefined}
          >
            <Icon size={17} strokeWidth={1.7} />
            <span>{label(itemLabel)}</span>
            <span className="nav-index">0{index + 1}</span>
          </button>
        ))}
      </nav>

      <div className="sidebar-bottom">
        <div className="sidebar-section-label">{label("sidebarSystem")}</div>
        <div className="sidebar-health">
          <div className={`health-dot${isConnected ? " is-online" : ""}`} />
          <div>
            <div className="health-title">{connectionLabel(runtime, label)}</div>
            <div className="health-caption">{label("databaseState")}</div>
          </div>
          <Disc3 className="health-icon" size={17} strokeWidth={1.5} />
        </div>
        <div className="sidebar-state-row">
          <span>{label("sidebarGame")}</span>
          <span className="state-value">{gameState}</span>
        </div>
        <div className="sidebar-state-row">
          <span>{label("sidebarLoader")}</span>
          <span className="state-value">{loaderState}</span>
        </div>
        <div className="sidebar-state-row">
          <span>{label("profileStatus")}</span>
          <span className="state-value">{modWorkspace?.profiles.find((profile) => profile.active)?.name ?? label("statusNotScanned")}</span>
        </div>
        <div className="sidebar-version">
          <span>UNKNOWN / CU</span>
          <span>{runtime.kind === "connected" ? `v${runtime.status.appVersion}` : "v—"}</span>
        </div>
      </div>
    </aside>
  );
}
