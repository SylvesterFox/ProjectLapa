import { ArrowUpRight, Box, Check, ChevronRight, CircleAlert, FolderCog, Layers3, RadioTower } from "lucide-react";
import { motion } from "framer-motion";
import type { ReactNode } from "react";
import type { LoaderStatus, ModWorkspace, RuntimeState, PageId } from "../../types/application";
import type { TranslationKey } from "../../i18n/translations";

interface OverviewProps {
  runtime: RuntimeState;
  loaderStatus: LoaderStatus | null;
  modWorkspace: ModWorkspace | null;
  label: (key: TranslationKey) => string;
  onNavigate: (page: PageId) => void;
  onRetry: () => void;
}

export function Overview({ runtime, loaderStatus, modWorkspace, label, onNavigate, onRetry }: OverviewProps) {
  const status = runtime.kind === "connected" ? runtime.status : null;
  const loader = loaderStatus?.provider;
  const activeProfile = modWorkspace?.profiles.find((profile) => profile.active);
  const enabledModCount = activeProfile?.enabledModCount;
  const loaderStateKey = !loaderStatus?.gameConfigured
    ? "loaderNeedsGame"
    : loader?.installed
      ? loader.valid
        ? loader.managedByApp ? "loaderInstalled" : "loaderUnmanaged"
        : "loaderBroken"
      : "loaderAbsent";

  return (
    <motion.div
      className="page-content"
      initial={{ opacity: 0, y: 8 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.24, ease: "easeOut" }}
    >
      <div className="page-heading">
        <div>
          <div className="eyebrow"><span className="eyebrow-square" /> {label("terminalReady")}</div>
          <h1>{label("overviewTitle")}</h1>
          <p>{label("overviewSubtitle")}</p>
        </div>
          <div className="heading-coordinate">CU / SYS<br /><span>LOCAL NODE / 01</span></div>
      </div>

      {runtime.kind === "error" && (
        <div className="warning-banner" role="alert">
          <CircleAlert size={18} />
          <span>{label("runtimeError")} {runtime.message}</span>
          <button type="button" onClick={onRetry}>{label("retry")}</button>
        </div>
      )}

      <section className="overview-grid" aria-label={label("overviewTitle")}>
        <article className="panel game-panel">
          <div className="panel-topline">
            <span className="panel-index">01 / {label("gameStatus")}</span>
            <span className={`state-chip${status?.gamePathValid ? " state-chip-online" : " state-chip-muted"}`}><span className="chip-dot" />{label(status ? (status.gamePath ? status.gamePathValid ? "gameVerified" : "gamePathInvalid" : "statusUnconfigured") : "statusNotScanned")}</span>
          </div>
          <div className="game-identity">
            <div className="game-emblem"><GameEmblem /></div>
            <div>
              <span className="micro-label">TARGET ENVIRONMENT</span>
              <h2>{label("gameName")}</h2>
            </div>
          </div>
          <div className="data-row">
            <span>{label("gamePath")}</span>
            <span className="data-value">{status ? status.gamePath ?? label("gamePathMissing") : label("statusNotScanned")}</span>
          </div>
          <div className="data-row">
            <span>{label("fileIntegrity")}</span>
            <span className="data-value status-muted"><span className="mini-ring" />{label("notChecked")}</span>
          </div>
          <button className="text-action" onClick={() => onNavigate("game")} type="button">
            {label("openGameSection")} <ArrowUpRight size={14} />
          </button>
          <div className="panel-corner" aria-hidden="true" />
        </article>

        <article className="panel modding-panel">
          <div className="panel-topline">
            <span className="panel-index">02 / {label("moddingStatus")}</span>
            <RadioTower size={16} className="panel-symbol" />
          </div>
          <div className="loader-readout">
            <div className="readout-icon"><Box size={22} strokeWidth={1.5} /></div>
            <div>
              <span className="micro-label">{label("loaderStatus")}</span>
              <strong>{label(loaderStatus ? loaderStateKey : "statusNotScanned")}</strong>
              <span className="readout-note">{loader?.version ? "BepInEx " + loader.version : loaderStatus?.runtime ? label(loaderStatus.runtime.runtime === "mono" ? "runtimeMono" : loaderStatus.runtime.runtime === "il2cpp" ? "runtimeIl2Cpp" : loaderStatus.runtime.runtime === "ambiguous" ? "runtimeAmbiguous" : "runtimeUnknown") : label("loaderPending")}</span>
            </div>
          </div>
          <div className="metric-grid">
            <Metric icon={<Layers3 size={15} />} label={label("installedMods")} value={modWorkspace ? String(modWorkspace.mods.length) : "—"} note={label(modWorkspace ? "modsInLibrary" : "statusNotScanned")} />
            <Metric icon={<Check size={15} />} label={label("activeMods")} value={enabledModCount === undefined ? "—" : String(enabledModCount)} note={activeProfile?.name ?? label("statusNotScanned")} />
            <Metric icon={<CircleAlert size={15} />} label={label("problemCount")} value="—" note={label("statusNotScanned")} />
          </div>
          <button className="panel-link" onClick={() => onNavigate("loaders")} type="button">
            {label("navLoaders")} <ChevronRight size={15} />
          </button>
          <div className="panel-corner" aria-hidden="true" />
        </article>

        <article className="panel profile-panel">
          <div className="panel-topline">
            <span className="panel-index">03 / {label("profileStatus")}</span>
            <span className="profile-tag">BUILD CONTROL</span>
          </div>
          <div className="profile-empty-mark"><FolderCog size={24} strokeWidth={1.4} /></div>
          <div className="profile-empty-copy">
            <h2>{activeProfile?.name ?? label("noActiveProfile")}</h2>
            <p>{activeProfile ? `${activeProfile.enabledModCount} / ${activeProfile.modCount} ${label("profilesEnabledMods")}` : label("profilePending")}</p>
          </div>
          <button className="panel-link" onClick={() => onNavigate("profiles")} type="button">
            {label("openProfiles")} <ChevronRight size={15} />
          </button>
          <div className="panel-corner" aria-hidden="true" />
        </article>

        <article className="panel quick-panel">
          <div className="panel-topline">
            <span className="panel-index">04 / {label("quickAccess")}</span>
            <span className="mono-label">LOCAL ROUTING</span>
          </div>
          <div className="quick-actions">
            <QuickAction icon="A" label={label("openMods")} onClick={() => onNavigate("mods")} />
            <QuickAction icon="B" label={label("openLoaders")} onClick={() => onNavigate("loaders")} />
            <QuickAction icon="C" label={label("openProfiles")} onClick={() => onNavigate("profiles")} />
          </div>
        </article>

        <article className="panel activity-panel">
          <div className="panel-topline">
            <span className="panel-index">05 / {label("activityLog")}</span>
            <span className="live-indicator"><span /> LOG STANDBY</span>
          </div>
          <div className="empty-log">
            <div className="log-rail"><span /><span /><span /></div>
            <p>{label("activityPending")}</p>
          </div>
        </article>
      </section>
    </motion.div>
  );
}

function Metric({ icon, label, value, note }: { icon: ReactNode; label: string; value: string; note: string }) {
  return (
    <div className="metric">
      <span className="metric-icon">{icon}</span>
      <span className="metric-label">{label}</span>
      <strong>{value}</strong>
      <span className="metric-note">{note}</span>
    </div>
  );
}

function QuickAction({ icon, label, onClick }: { icon: string; label: string; onClick: () => void }) {
  return (
    <button className="quick-action" onClick={onClick} type="button">
      <span className="quick-key">{icon}</span>
      <span>{label}</span>
      <ArrowUpRight size={14} />
    </button>
  );
}

function GameEmblem() {
  return (
    <div className="emblem-grid" aria-hidden="true">
      <span /><span /><span /><span /><span /><span /><span /><span /><span />
    </div>
  );
}
