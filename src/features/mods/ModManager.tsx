import { useEffect, useMemo, useState } from "react";
import { createPortal } from "react-dom";
import { Archive, Check, CheckCircle2, FileArchive, FileText, FolderOpen, PackageOpen, Plus, Search, ShieldCheck, Trash2, X } from "lucide-react";
import type { TranslationKey } from "../../i18n/translations";
import type { ModImportPlan, ModRecord, ModWorkspace } from "../../types/application";
import {
  chooseModArchive,
  installModImport,
  isDesktopRuntimeAvailable,
  loadModWorkspace,
  prepareModImport,
  removeMod,
  setModEnabled,
} from "../../services/desktop";

interface ModManagerProps {
  label: (key: TranslationKey) => string;
  initialProfileId?: string;
  onWorkspaceChange: (workspace: ModWorkspace) => void;
}

type ModFilter = "all" | "enabled" | "disabled";

export function ModManager({ label, initialProfileId, onWorkspaceChange }: ModManagerProps) {
  const [workspace, setWorkspace] = useState<ModWorkspace | null>(null);
  const [plan, setPlan] = useState<ModImportPlan | null>(null);
  const [name, setName] = useState("");
  const [version, setVersion] = useState("");
  const [author, setAuthor] = useState("");
  const [description, setDescription] = useState("");
  const [search, setSearch] = useState("");
  const [filter, setFilter] = useState<ModFilter>("all");
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const desktopAvailable = isDesktopRuntimeAvailable();

  async function refresh(profileId?: string) {
    setBusy("load");
    setError(null);
    try {
      const next = await loadModWorkspace(profileId);
      setWorkspace(next);
      onWorkspaceChange(next);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(null);
    }
  }

  useEffect(() => {
    if (desktopAvailable) void refresh(initialProfileId);
    // Load once when the desktop feature is mounted.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [desktopAvailable, initialProfileId]);

  const visibleMods = useMemo(() => {
    const query = search.trim().toLocaleLowerCase();
    return (workspace?.mods ?? []).filter((mod) => {
      if (filter === "enabled" && !mod.enabled) return false;
      if (filter === "disabled" && mod.enabled) return false;
      return !query || [mod.name, mod.version, mod.author, mod.description, mod.sourceArchive]
        .some((value) => value?.toLocaleLowerCase().includes(query));
    });
  }, [filter, search, workspace]);

  async function openImportReview() {
    setError(null);
    setNotice(null);
    try {
      const archivePath = await chooseModArchive();
      if (!archivePath) return;
      setBusy("prepare");
      const prepared = await prepareModImport(archivePath);
      setPlan(prepared);
      setName(prepared.defaultName);
      setVersion("");
      setAuthor("");
      setDescription("");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(null);
    }
  }

  async function confirmImport() {
    if (!plan || !workspace || !name.trim()) return;
    setBusy("import");
    setError(null);
    setNotice(null);
    try {
      const next = await installModImport({
        planId: plan.planId,
        profileId: workspace.selectedProfileId,
        name,
        version: version.trim() || null,
        author: author.trim() || null,
        description,
      });
      setWorkspace(next);
      onWorkspaceChange(next);
      setPlan(null);
      setNotice(label("modsImportSuccess"));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(null);
    }
  }

  async function toggleMod(mod: ModRecord) {
    if (!workspace) return;
    setBusy(mod.id);
    setError(null);
    try {
      const next = await setModEnabled(workspace.selectedProfileId, mod.id, !mod.enabled);
      setWorkspace(next);
      onWorkspaceChange(next);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(null);
    }
  }

  async function deleteMod(mod: ModRecord) {
    if (!window.confirm(`${label("modsRemoveConfirm")}\n\n${mod.name}`)) return;
    setBusy(mod.id);
    setError(null);
    setNotice(null);
    try {
      const next = await removeMod(mod.id, workspace?.selectedProfileId ?? "");
      setWorkspace(next);
      onWorkspaceChange(next);
      setNotice(label("modsRemoved"));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(null);
    }
  }

  const selectedProfile = workspace?.profiles.find((profile) => profile.id === workspace.selectedProfileId);
  const enabledCount = workspace?.mods.filter((mod) => mod.enabled).length ?? 0;

  return (
    <div className="library-layout">
      <section className="panel library-toolbar">
        <div className="library-toolbar-main">
          <label className="library-profile-select">
            <span className="micro-label">{label("modsProfile")}</span>
            <select
              value={workspace?.selectedProfileId ?? ""}
              disabled={!workspace || busy !== null}
              onChange={(event) => void refresh(event.target.value)}
            >
              {workspace?.profiles.map((profile) => <option value={profile.id} key={profile.id}>{profile.name}{profile.active ? ` · ${label("profilesActiveShort")}` : ""}</option>)}
            </select>
          </label>
          <div className="library-summary">
            <span><strong>{workspace?.mods.length ?? "—"}</strong> {label("modsCount")}</span>
            <span><strong>{workspace ? enabledCount : "—"}</strong> {label("modsEnabledCount")}</span>
          </div>
        </div>
        <div className="library-actions">
          <button className="industrial-button primary" type="button" disabled={!desktopAvailable || busy !== null} onClick={() => void openImportReview()}>
            {busy === "prepare" ? <span className="pixel-progress" /> : <Plus size={15} />}
            {busy === "prepare" ? label("modsInspecting") : label("modsImportZip")}
          </button>
        </div>
        <div className="panel-corner" aria-hidden="true" />
      </section>

      <section className="panel mod-library-panel">
        <div className="mod-list-toolbar">
          <label className="mod-search">
            <Search size={16} />
            <input value={search} onChange={(event) => setSearch(event.target.value)} placeholder={label("modsSearch")} />
          </label>
          <div className="mod-filter-tabs" role="group" aria-label={label("modsFilterLabel")}>
            {(["all", "enabled", "disabled"] as const).map((value) => (
              <button type="button" key={value} className={filter === value ? "is-selected" : ""} onClick={() => setFilter(value)}>
                {label(value === "all" ? "modsFilterAll" : value === "enabled" ? "modsFilterEnabled" : "modsFilterDisabled")}
              </button>
            ))}
          </div>
        </div>

        {!desktopAvailable ? (
          <div className="library-empty"><PackageOpen size={26} /><p>{label("desktopRequired")}</p></div>
        ) : busy === "load" && !workspace ? (
          <div className="library-empty"><span className="pixel-progress" /><p>{label("modsLoading")}</p></div>
        ) : !workspace?.mods.length ? (
          <div className="library-empty"><Archive size={28} /><p>{label("modsEmpty")}</p><span>{label("modsEmptyHint")}</span></div>
        ) : !visibleMods.length ? (
          <div className="library-empty"><Search size={26} /><p>{label("modsNoMatch")}</p></div>
        ) : (
          <div className="mod-card-list">
            {visibleMods.map((mod) => (
              <article className="mod-entry" key={mod.id}>
                <div className={`mod-entry-icon${mod.enabled ? " is-enabled" : ""}`}><PackageOpen size={20} strokeWidth={1.6} /></div>
                <div className="mod-entry-content">
                  <div className="mod-entry-heading">
                    <div className="mod-entry-title"><h2>{mod.name}</h2><span className={`mod-state-tag${mod.enabled ? " is-enabled" : ""}`}><i />{label(mod.enabled ? "modsEnabled" : "modsDisabled")}</span></div>
                    <div className="mod-entry-actions">
                      <button className={`industrial-button${mod.enabled ? "" : " primary"}`} type="button" disabled={busy !== null} onClick={() => void toggleMod(mod)}>
                        {busy === mod.id ? <span className="pixel-progress" /> : mod.enabled ? <X size={14} /> : <Check size={14} />}
                        {label(mod.enabled ? "modsDisable" : "modsEnable")}
                      </button>
                      <button className="icon-button danger-text" type="button" title={label("modsRemove")} aria-label={`${label("modsRemove")} ${mod.name}`} disabled={busy !== null} onClick={() => void deleteMod(mod)}><Trash2 size={16} /></button>
                    </div>
                  </div>
                  {mod.description && <p className="mod-description">{mod.description}</p>}
                  <div className="mod-entry-meta">
                    {mod.version && <span>{label("modsVersion")}: <strong>{mod.version}</strong></span>}
                    {mod.author && <span>{label("modsAuthor")}: <strong>{mod.author}</strong></span>}
                    <span><FileText size={13} />{mod.fileCount} {label("modsFilesCount")}</span>
                    <span><FileArchive size={13} />{formatBytes(mod.unpackedBytes)}</span>
                  </div>
                  {mod.sourceArchive && <div className="mod-source-line"><FolderOpen size={13} /><span>{label("modsSourceArchive")}: {mod.sourceArchive}</span></div>}
                </div>
                <div className="panel-corner" aria-hidden="true" />
              </article>
            ))}
          </div>
        )}
        <div className="panel-corner" aria-hidden="true" />
      </section>

      <p className="mod-library-note"><ShieldCheck size={14} />{label("modsStorageNote")}{selectedProfile ? ` · ${selectedProfile.name}` : ""}</p>
      {notice && <div className="loader-toast success" role="status"><CheckCircle2 size={16} />{notice}</div>}
      {error && <div className="loader-toast error" role="alert"><X size={16} /><div><strong>{label("modsOperationError")}</strong><p>{error}</p></div></div>}

      {plan && createPortal(
        <div className="modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.target === event.currentTarget && busy === null) setPlan(null); }}>
          <section className="panel import-review-modal" role="dialog" aria-modal="true" aria-labelledby="import-review-title">
            <div className="panel-topline"><span className="panel-index">{label("modsImportReview")}</span><button className="icon-button" type="button" aria-label={label("modsCancel")} onClick={() => setPlan(null)} disabled={busy !== null}><X size={17} /></button></div>
            <div className="import-review-heading"><div className="readout-icon"><Archive size={21} /></div><div><h2 id="import-review-title">{plan.archiveName}</h2><p>{label("modsReviewNote")}</p></div></div>
            <div className="loader-plan-metrics">
              <LoaderFact label={label("modsFileCount")} value={String(plan.fileCount)} />
              <LoaderFact label={label("modsUnpackedSize")} value={formatBytes(plan.unpackedBytes)} />
              <LoaderFact label={label("modsArchiveHash")} value="SHA-256" />
            </div>
            <div className="loader-hash"><span>{label("modsArchiveHash")}</span><code>{plan.archiveSha256}</code></div>
            <label className="import-field"><span>{label("modsName")}</span><input value={name} maxLength={80} onChange={(event) => setName(event.target.value)} autoFocus /></label>
            <div className="import-field-row">
              <label className="import-field"><span>{label("modsVersionOptional")}</span><input value={version} maxLength={64} onChange={(event) => setVersion(event.target.value)} /></label>
              <label className="import-field"><span>{label("modsAuthorOptional")}</span><input value={author} maxLength={80} onChange={(event) => setAuthor(event.target.value)} /></label>
            </div>
            <label className="import-field"><span>{label("modsDescriptionOptional")}</span><textarea value={description} maxLength={1000} rows={3} onChange={(event) => setDescription(event.target.value)} /></label>
            <div className="import-target-note"><FolderOpen size={14} />{label("modsWillAddTo")} <strong>{selectedProfile?.name ?? label("modsNoProfile")}</strong></div>
            <div className="import-file-review">
              <span className="micro-label">{label("modsArchiveFiles")}</span>
              <ul>{plan.files.map((file) => <li key={file}><FileText size={13} /><code>{file}</code></li>)}</ul>
              {plan.filesTruncated && <p>{label("modsMoreFiles").replace("{count}", String(plan.fileCount - plan.files.length))}</p>}
            </div>
            <div className="import-modal-actions">
              <button className="industrial-button" type="button" disabled={busy !== null} onClick={() => setPlan(null)}>{label("modsCancel")}</button>
              <button className="industrial-button primary" type="button" disabled={busy !== null || !name.trim() || !workspace} onClick={() => void confirmImport()}>
                {busy === "import" ? <span className="pixel-progress" /> : <CheckCircle2 size={15} />}
                {busy === "import" ? label("modsImporting") : label("modsConfirmImport")}
              </button>
            </div>
            <div className="panel-corner" aria-hidden="true" />
          </section>
        </div>,
        document.body,
      )}
    </div>
  );
}

function LoaderFact({ label, value }: { label: string; value: string }) {
  return <div className="loader-fact"><span>{label}</span><strong>{value}</strong></div>;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / 1024 / 1024).toFixed(2)} MiB`;
}
