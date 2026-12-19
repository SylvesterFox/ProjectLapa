import { useState } from "react";
import { AlertTriangle, CheckCircle2, FolderSearch, HardDrive, LoaderCircle, Search } from "lucide-react";
import type { ApplicationStatus, GameDiscovery } from "../../types/application";
import type { TranslationKey } from "../../i18n/translations";
import { discoverGame, isDesktopRuntimeAvailable, saveGameDirectory, selectGameDirectory } from "../../services/desktop";
import type { RuntimeState } from "../../types/application";

interface GameSetupProps {
  runtime: RuntimeState;
  label: (key: TranslationKey) => string;
  onSaved: (status: ApplicationStatus) => void;
}

export function GameSetup({ runtime, label, onSaved }: GameSetupProps) {
  const [discovery, setDiscovery] = useState<GameDiscovery | null>(null);
  const [busy, setBusy] = useState<"scan" | "save" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const desktopAvailable = isDesktopRuntimeAvailable();
  const storedPath = runtime.kind === "connected" ? runtime.status.gamePath : null;
  const pathValid = runtime.kind === "connected" ? runtime.status.gamePathValid : null;
  const displayedPath = runtime.kind === "connected"
    ? storedPath ?? label("gamePathMissing")
    : label("desktopRequired");

  async function scanSteam() {
    setBusy("scan");
    setError(null);
    try {
      setDiscovery(await discoverGame());
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(null);
    }
  }

  async function chooseFolder() {
    setError(null);
    try {
      const path = await selectGameDirectory();
      if (path) await savePath(path);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  }

  async function savePath(path: string) {
    setBusy("save");
    setError(null);
    try {
      const status = await saveGameDirectory(path);
      onSaved(status);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="game-setup-layout">
      <section className="panel game-setup-panel">
        <div className="panel-topline">
          <span className="panel-index">01 / {label("gameStatus")}</span>
          <span className={`state-chip${pathValid ? " state-chip-online" : " state-chip-muted"}`}>
            <span className="chip-dot" />
            {pathValid === true ? label("gameVerified") : pathValid === false ? label("gamePathInvalid") : label("statusNotScanned")}
          </span>
        </div>

        <div className="configured-path">
          <div className="readout-icon"><HardDrive size={21} strokeWidth={1.5} /></div>
          <div className="configured-path-copy">
            <span className="micro-label">{label("gamePath")}</span>
            <strong>{displayedPath}</strong>
            {pathValid === false && <small>{label("gameExecutableExpected")}</small>}
          </div>
        </div>

        <div className="game-setup-actions">
          <button className="industrial-button primary" type="button" onClick={() => void scanSteam()} disabled={!desktopAvailable || busy !== null}>
            {busy === "scan" ? <LoaderCircle className="spin" size={15} /> : <Search size={15} />}
            {busy === "scan" ? label("scanningSteam") : label("scanSteam")}
          </button>
          <button className="industrial-button" type="button" onClick={() => void chooseFolder()} disabled={!desktopAvailable || busy !== null}>
            {busy === "save" ? <LoaderCircle className="spin" size={15} /> : <FolderSearch size={15} />}
            {busy === "save" ? label("validatingGamePath") : label("chooseGameFolder")}
          </button>
        </div>

        {!desktopAvailable && <p className="game-hint">{label("desktopRequired")}</p>}
        {error && <div className="game-error" role="alert"><AlertTriangle size={16} /><span>{label("gameValidationError")} {error}</span></div>}
        {runtime.kind === "connected" && storedPath && pathValid && (
          <div className="game-success"><CheckCircle2 size={16} />{label("gameVerified")}</div>
        )}
        <div className="panel-corner" aria-hidden="true" />
      </section>

      <section className="panel steam-results-panel">
        <div className="panel-topline">
          <span className="panel-index">02 / {label("steamScanResults")}</span>
          <span className="mono-label">APP ID 4576490</span>
        </div>
        {!discovery ? (
          <div className="scan-empty"><FolderSearch size={22} strokeWidth={1.4} /><p>{label("steamScanPrompt")}</p></div>
        ) : discovery.installations.length === 0 ? (
          <div className="scan-empty">
            <AlertTriangle size={21} strokeWidth={1.4} />
            <p>{label(discovery.steamFound ? "gameNotFound" : "steamNotFound")}</p>
            {discovery.steamRoots.map((root) => <code key={root}>{root}</code>)}
          </div>
        ) : (
          <div className="installation-list">
            {discovery.installations.map((installation) => (
              <article className="installation-result" key={installation.path}>
                <div className="installation-result-main">
                  <CheckCircle2 size={16} />
                  <div>
                    <strong>{label("gameInstallationFound")}</strong>
                    <code>{installation.path}</code>
                    <span>{label("steamLibrary")}: {installation.libraryPath}</span>
                    {installation.buildId && <span>{label("steamBuildId")}: {installation.buildId}</span>}
                  </div>
                </div>
                <button className="select-installation" type="button" disabled={busy !== null} onClick={() => void savePath(installation.path)}>
                  {label("useGameFolder")}
                </button>
              </article>
            ))}
          </div>
        )}
        {discovery?.warnings.map((warning, index) => (
          <div className="scan-warning" key={`${index}-${warning}`}><AlertTriangle size={14} />{warning}</div>
        ))}
        {discovery?.steamFound && <div className="steam-found-note">{label("steamFound")}</div>}
        <div className="panel-corner" aria-hidden="true" />
      </section>
    </div>
  );
}
