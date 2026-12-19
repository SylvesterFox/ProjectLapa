import { useEffect, useState } from "react";
import { AlertTriangle, Archive, CheckCircle2, CircleHelp, Cpu, Download, FileCheck2, FileWarning, LoaderCircle, RefreshCw, ShieldCheck, Trash2 } from "lucide-react";
import type { TranslationKey } from "../../i18n/translations";
import {
  installBepInEx,
  isDesktopRuntimeAvailable,
  loadLoaderStatus,
  prepareBepInExInstall,
  uninstallBepInEx,
} from "../../services/desktop";
import type { LoaderInstallPlan, LoaderStatus, RuntimeReport } from "../../types/application";

interface LoaderControlProps {
  initialStatus: LoaderStatus | null;
  label: (key: TranslationKey) => string;
  onStatusChange: (status: LoaderStatus) => void;
}

type BusyAction = "scan" | "prepare" | "install" | "uninstall" | null;

export function LoaderControl({ initialStatus, label, onStatusChange }: LoaderControlProps) {
  const [status, setStatus] = useState<LoaderStatus | null>(initialStatus);
  const [plan, setPlan] = useState<LoaderInstallPlan | null>(null);
  const [busy, setBusy] = useState<BusyAction>(null);
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);
  const desktopAvailable = isDesktopRuntimeAvailable();

  async function refreshStatus(action: BusyAction = "scan") {
    setBusy(action);
    setError(null);
    try {
      const next = await loadLoaderStatus();
      setStatus(next);
      onStatusChange(next);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(null);
    }
  }

  useEffect(() => {
    setStatus(initialStatus);
    if (desktopAvailable) void refreshStatus();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initialStatus?.gamePath, desktopAvailable]);

  async function prepareInstall() {
    setBusy("prepare");
    setError(null);
    setSuccess(null);
    setPlan(null);
    try {
      setPlan(await prepareBepInExInstall());
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(null);
    }
  }

  async function confirmInstall() {
    if (!plan || plan.conflicts.length > 0) return;
    setBusy("install");
    setError(null);
    setSuccess(null);
    try {
      await installBepInEx(plan.planId);
      setPlan(null);
      setSuccess(label("loaderInstallSuccess"));
      await refreshStatus("install");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
      await refreshStatus("scan");
    } finally {
      setBusy(null);
    }
  }

  async function confirmUninstall() {
    if (!window.confirm(label("loaderConfirmRemove"))) return;
    setBusy("uninstall");
    setError(null);
    setSuccess(null);
    try {
      await uninstallBepInEx();
      setPlan(null);
      setSuccess(label("loaderRemoveSuccess"));
      await refreshStatus("uninstall");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
      await refreshStatus("scan");
    } finally {
      setBusy(null);
    }
  }

  const loader = status?.provider;
  const loaderLabel = !status?.gameConfigured
    ? label("loaderNeedsGame")
    : loader?.installed
      ? loader.valid
        ? loader.managedByApp ? label("loaderInstalled") : label("loaderUnmanaged")
        : label("loaderBroken")
      : label("loaderAbsent");
  const canPrepare = Boolean(status?.canInstall && busy === null && desktopAvailable);
  const runtimeSupported = status?.runtime?.runtime === "mono" && status.runtime.architecture === "x64";
  const busyLabel = busy === "scan" ? label("scanningLoader")
    : busy === "prepare" ? label("preparingLoader")
      : busy === "install" ? label("installingLoader")
        : busy === "uninstall" ? label("uninstallingLoader") : "";

  return (
    <div className="loader-control-layout">
      <section className="panel loader-overview-panel">
        <div className="panel-topline">
          <span className="panel-index">01 / {label("loaderProvider")}</span>
          <span className={`state-chip${loader?.installed && loader.valid ? " state-chip-online" : " state-chip-muted"}`}>
            <span className="chip-dot" />{loaderLabel}
          </span>
        </div>

        <div className="loader-provider-identity">
          <div className="readout-icon"><Cpu size={23} strokeWidth={1.5} /></div>
          <div>
            <span className="micro-label">{label("loaderState")}</span>
            <h2>{loader?.name ?? "BepInEx"}</h2>
            <p>{loader?.managedByApp ? label("loaderManaged") : loader?.installed ? label("loaderUnmanaged") : label("loaderDownloadFirst")}</p>
          </div>
        </div>

        <div className="loader-facts-grid">
          <LoaderFact label={label("gameRuntime")} value={runtimeValue(status?.runtime ?? null, label)} />
          <LoaderFact label={label("executableArch")} value={architectureValue(status?.runtime ?? null, label)} />
          <LoaderFact label={label("unityVersion")} value={status?.runtime?.unityVersion ?? "—"} />
          <LoaderFact label={label("loaderVersion")} value={loader?.version ?? "—"} />
        </div>

        {status?.runtime?.evidence.length ? (
          <div className="loader-evidence">
            <span className="micro-label">{label("loaderEvidence")}</span>
            {status.runtime.evidence.map((item) => <code key={item}>{item}</code>)}
          </div>
        ) : null}

        {!status?.gameConfigured && <div className="loader-hint"><CircleHelp size={15} />{label("loaderNotConfigured")}</div>}
        {status?.error && <div className="loader-warning"><AlertTriangle size={15} /><span>{status.error}</span></div>}
        {status?.provider.issues.map((issue) => (
          <div className="loader-warning" key={issue}><FileWarning size={15} /><span>{issue}</span></div>
        ))}
        {loader?.installed && !loader.managedByApp && (
          <div className="loader-warning"><ShieldCheck size={15} /><span>{label("loaderUnmanagedHelp")}</span></div>
        )}
        {status?.gameConfigured && status.runtime && !runtimeSupported && !loader?.installed && (
          <div className="loader-warning"><AlertTriangle size={15} /><span>{label("loaderUnsupported")}</span></div>
        )}

        <div className="loader-actions">
          <button className="industrial-button" type="button" disabled={!desktopAvailable || busy !== null} onClick={() => void refreshStatus()}>
            {busy === "scan" ? <LoaderCircle className="spin" size={15} /> : <RefreshCw size={15} />}
            {busy === "scan" ? label("scanningLoader") : label("scanLoader")}
          </button>
          <button className="industrial-button primary" type="button" disabled={!canPrepare} onClick={() => void prepareInstall()}>
            {busy === "prepare" ? <LoaderCircle className="spin" size={15} /> : <Download size={15} />}
            {busy === "prepare" ? label("preparingLoader") : loader?.managedByApp ? label("updateLoader") : label("prepareLoader")}
          </button>
          {status?.canUninstall && (
            <button className="industrial-button danger-button" type="button" disabled={busy !== null} onClick={() => void confirmUninstall()}>
              {busy === "uninstall" ? <LoaderCircle className="spin" size={15} /> : <Trash2 size={15} />}
              {busy === "uninstall" ? label("uninstallingLoader") : label("uninstallLoader")}
            </button>
          )}
        </div>
        {busy && <div className="loader-progress" role="status"><span className="pixel-progress" /><span>{busyLabel}</span></div>}
        {!desktopAvailable && <p className="loader-hint">{label("desktopRequired")}</p>}
        <p className="loader-method-note">{label("loaderRuntimeNotice")}</p>
        <div className="panel-corner" aria-hidden="true" />
      </section>

      <section className="panel loader-release-panel">
        <div className="panel-topline">
          <span className="panel-index">02 / {label("loaderPlan")}</span>
          <a className="official-release-link" href="https://github.com/BepInEx/BepInEx/releases/tag/v5.4.23.6" target="_blank" rel="noreferrer">
            {label("officialBepInEx")}
          </a>
        </div>
        {plan ? (
          <>
            <div className="loader-plan-summary">
              <div className="readout-icon"><Archive size={21} /></div>
              <div><strong>BepInEx {plan.version} / Windows x64</strong><p>{label("loaderPlanIntro")}</p></div>
            </div>
            <div className="loader-plan-metrics">
              <LoaderFact label={label("plannedFiles")} value={String(plan.fileCount)} />
              <LoaderFact label={label("unpackedSize")} value={(plan.unpackedBytes / 1024 / 1024).toFixed(2) + " MiB"} />
              <LoaderFact label={label("loaderChecksum")} value="SHA-256 OK" />
            </div>
            <div className="loader-hash"><span>{label("loaderChecksum")}</span><code>{plan.sha256}</code></div>
            {plan.conflicts.length > 0 ? (
              <div className="loader-conflict-block" role="alert">
                <strong><AlertTriangle size={15} />{label("loaderConflicts")}</strong>
                <p>{label("loaderConflictHelp")}</p>
                <ul>{plan.conflicts.map((item) => <li key={item}><code>{item}</code></li>)}</ul>
              </div>
            ) : (
              <div className="loader-no-conflicts"><CheckCircle2 size={15} />{label("loaderNoConflicts")}</div>
            )}
            <div className="loader-file-list">
              <span className="micro-label">{label("loaderFiles")}</span>
              <ul>{plan.files.map((file) => <li key={file}><FileCheck2 size={13} /><code>{file}</code></li>)}</ul>
            </div>
            <button className="industrial-button primary loader-confirm-button" type="button" disabled={busy !== null || plan.conflicts.length > 0} onClick={() => void confirmInstall()}>
              {busy === "install" ? <LoaderCircle className="spin" size={15} /> : <CheckCircle2 size={15} />}
              {busy === "install" ? label("installingLoader") : plan.isUpdate ? label("updateLoader") : label("installLoader")}
            </button>
          </>
        ) : (
          <div className="loader-release-empty">
            <Archive size={25} strokeWidth={1.4} />
            <p>{label("loaderDownloadFirst")}</p>
            <span>BepInEx 5.4.23.6 · Mono · x64</span>
          </div>
        )}
        <div className="panel-corner" aria-hidden="true" />
      </section>

      {status?.logs.length ? (
        <section className="panel loader-logs-panel">
          <div className="panel-topline"><span className="panel-index">03 / {label("loaderLogs")}</span><span className="mono-label">LAST {status.logs.length} LINES</span></div>
          <pre>{status.logs.join("\n")}</pre>
          <div className="panel-corner" aria-hidden="true" />
        </section>
      ) : status?.provider.installed ? (
        <section className="panel loader-logs-empty"><span className="panel-index">03 / {label("loaderLogs")}</span><p>{label("loaderLogsEmpty")}</p></section>
      ) : null}

      {success && <div className="loader-toast success" role="status"><CheckCircle2 size={16} />{success}</div>}
      {error && <div className="loader-toast error" role="alert"><AlertTriangle size={16} /><div><strong>{label("loaderOperationError")}</strong><p>{error}</p></div></div>}
      <p className="loader-backup-note"><ShieldCheck size={14} />{label("loaderBackupsNote")}</p>
    </div>
  );
}

function LoaderFact({ label, value }: { label: string; value: string }) {
  return <div className="loader-fact"><span>{label}</span><strong>{value}</strong></div>;
}

function runtimeValue(runtime: RuntimeReport | null, label: (key: TranslationKey) => string) {
  if (!runtime) return "—";
  const keys: Record<RuntimeReport["runtime"], TranslationKey> = {
    mono: "runtimeMono",
    il2cpp: "runtimeIl2Cpp",
    unknown: "runtimeUnknown",
    ambiguous: "runtimeAmbiguous",
  };
  return label(keys[runtime.runtime]);
}

function architectureValue(runtime: RuntimeReport | null, label: (key: TranslationKey) => string) {
  if (!runtime) return "—";
  const keys: Record<RuntimeReport["architecture"], TranslationKey> = {
    x64: "archX64",
    x86: "archX86",
    arm64: "archArm64",
    unknown: "archUnknown",
  };
  return label(keys[runtime.architecture]);
}
