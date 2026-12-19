import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { Boxes, Check, CheckCircle2, Copy, FolderCog, HardDriveDownload, Pencil, Plus, Shield, Trash2, X } from "lucide-react";
import type { TranslationKey } from "../../i18n/translations";
import type { LoaderStatus, ModWorkspace, ProfileRecord } from "../../types/application";
import {
  applyActiveProfile,
  activateProfile,
  createProfile,
  deleteProfile,
  isDesktopRuntimeAvailable,
  loadModWorkspace,
  updateProfile,
} from "../../services/desktop";

interface ProfileManagerProps {
  label: (key: TranslationKey) => string;
  loaderStatus: LoaderStatus | null;
  onNavigateToMods: (profileId: string) => void;
  onWorkspaceChange: (workspace: ModWorkspace) => void;
}

export function ProfileManager({ label, loaderStatus, onNavigateToMods, onWorkspaceChange }: ProfileManagerProps) {
  const [workspace, setWorkspace] = useState<ModWorkspace | null>(null);
  const [editing, setEditing] = useState<ProfileRecord | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [copyMods, setCopyMods] = useState(true);
  const [copyFromProfileId, setCopyFromProfileId] = useState<string | null>(null);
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
    if (desktopAvailable) void refresh();
    // Load once when the desktop feature is mounted.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [desktopAvailable]);

  function openCreate() {
    setEditing(null);
    setName("");
    setDescription("");
    setCopyMods(true);
    setCopyFromProfileId(workspace?.activeProfileId ?? null);
    setFormOpen(true);
    setError(null);
  }

  function openEdit(profile: ProfileRecord) {
    setEditing(profile);
    setName(profile.name);
    setDescription(profile.description);
    setCopyFromProfileId(null);
    setFormOpen(true);
    setError(null);
  }

  async function saveProfile() {
    if (!name.trim()) return;
    setBusy(editing ? "update" : "create");
    setError(null);
    setNotice(null);
    try {
      const next = editing
        ? await updateProfile({ profileId: editing.id, name, description })
        : await createProfile({
            name,
            description,
            copyFromProfileId: copyMods ? copyFromProfileId : null,
          });
      setWorkspace(next);
      onWorkspaceChange(next);
      setFormOpen(false);
      setNotice(label(editing ? "profilesSaved" : "profilesCreated"));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(null);
    }
  }

  async function activate(profile: ProfileRecord) {
    if (profile.active) return;
    setBusy(profile.id);
    setError(null);
    setNotice(null);
    try {
      const next = await activateProfile(profile.id);
      setWorkspace(next);
      onWorkspaceChange(next);
      setNotice(label("profilesActivated"));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(null);
    }
  }

  async function remove(profile: ProfileRecord) {
    if (!window.confirm(`${label("profilesConfirmDelete")}\n\n${profile.name}`)) return;
    setBusy(profile.id);
    setError(null);
    setNotice(null);
    try {
      const next = await deleteProfile(profile.id);
      setWorkspace(next);
      onWorkspaceChange(next);
      setNotice(label("profilesDeleted"));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(null);
    }
  }

  async function apply(profile: ProfileRecord) {
    if (!profile.active || busy !== null) return;
    if (!window.confirm(`${label("profilesApplyConfirm")}\n\n${profile.name}`)) return;
    setBusy(`deploy-${profile.id}`);
    setError(null);
    setNotice(null);
    try {
      const result = await applyActiveProfile(profile.id);
      const summary = label("profilesApplied")
        .replace("{mods}", String(result.modCount))
        .replace("{files}", String(result.fileCount));
      setNotice(`${summary}${result.backupSaved ? ` ${label("profilesBackupSaved")}` : ""}`);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(null);
    }
  }

  const selected = workspace?.profiles.find((profile) => profile.id === workspace.selectedProfileId);

  return (
    <div className="profiles-layout">
      <section className="panel profiles-toolbar">
        <div className="profile-overview-mark"><FolderCog size={24} strokeWidth={1.4} /></div>
        <div className="profile-overview-copy"><span className="micro-label">{label("profilesOverview")}</span><strong>{workspace?.profiles.length ?? "—"} / {label("profilesBuilds")}</strong><p>{label("profilesIsolationNote")}</p></div>
        <button className="industrial-button primary" type="button" disabled={!desktopAvailable || busy !== null} onClick={openCreate}><Plus size={15} />{label("profilesCreate")}</button>
        <div className="panel-corner" aria-hidden="true" />
      </section>

      {!desktopAvailable ? (
        <section className="panel library-empty"><FolderCog size={26} /><p>{label("desktopRequired")}</p></section>
      ) : busy === "load" && !workspace ? (
        <section className="panel library-empty"><span className="pixel-progress" /><p>{label("profilesLoading")}</p></section>
      ) : (
        <section className="profile-card-list">
          {workspace?.profiles.map((profile, index) => (
            <article className={`panel profile-card${profile.active ? " is-active" : ""}${selected?.id === profile.id ? " is-selected" : ""}`} key={profile.id}>
              <div className="profile-card-topline">
                <span className="panel-index">BUILD / {String(index + 1).padStart(2, "0")}</span>
                <span className={`profile-state${profile.active ? " is-active" : ""}`}><i />{label(profile.active ? "profilesActive" : "profilesStandby")}</span>
              </div>
              <button className="profile-card-select" type="button" onClick={() => void refresh(profile.id)} disabled={busy !== null}>
                <div className="profile-card-icon"><Boxes size={20} /></div>
                <div><h2>{profile.name}</h2><p>{profile.description || label("profilesNoDescription")}</p></div>
              </button>
              <div className="profile-card-stats">
                <span><strong>{profile.modCount}</strong>{label("profilesMods")}</span>
                <span><strong>{profile.enabledModCount}</strong>{label("profilesEnabledMods")}</span>
                <span><strong>{profile.createdAt.slice(0, 10)}</strong>{label("profilesCreatedAt")}</span>
              </div>
              <div className="profile-card-actions">
                <button className="industrial-button primary" type="button" disabled={busy !== null || profile.active} onClick={() => void activate(profile)}>
                  {busy === profile.id ? <span className="pixel-progress" /> : profile.active ? <CheckCircle2 size={14} /> : <Check size={14} />}
                  {label(profile.active ? "profilesActive" : "profilesActivate")}
                </button>
                <button className="industrial-button" type="button" disabled={busy !== null} onClick={() => { setCopyMods(true); setCopyFromProfileId(profile.id); setName(Array.from(`${profile.name} ${label("profilesCopySuffix")}`).slice(0, 48).join("")); setDescription(profile.description); setEditing(null); setFormOpen(true); }}><Copy size={14} />{label("profilesDuplicate")}</button>
                <button className="industrial-button" type="button" disabled={busy !== null} onClick={() => { void refresh(profile.id).then(() => onNavigateToMods(profile.id)); }}><Boxes size={14} />{label("profilesManageMods")}</button>
                <button className="icon-button" type="button" title={label("profilesRename")} aria-label={`${label("profilesRename")} ${profile.name}`} disabled={busy !== null} onClick={() => openEdit(profile)}><Pencil size={15} /></button>
                <button className="icon-button danger-text" type="button" title={label("profilesDelete")} aria-label={`${label("profilesDelete")} ${profile.name}`} disabled={busy !== null || profile.id === "vanilla"} onClick={() => void remove(profile)}><Trash2 size={15} /></button>
              </div>
              {profile.active && (
                <div className="profile-deploy-panel">
                  <p>{label("profilesDeployHint")}</p>
                  <button
                    className="industrial-button primary"
                    type="button"
                    disabled={busy !== null || !loaderStatus?.gameConfigured || !loaderStatus.provider.installed || !loaderStatus.provider.valid}
                    onClick={() => void apply(profile)}
                  >
                    {busy === `deploy-${profile.id}` ? <span className="pixel-progress" /> : <HardDriveDownload size={15} />}
                    {label(busy === `deploy-${profile.id}` ? "profilesApplying" : "profilesApplyActive")}
                  </button>
                  {(!loaderStatus?.gameConfigured || !loaderStatus.provider.installed || !loaderStatus.provider.valid) && (
                    <small>{label("profilesApplyNeedsLoader")}</small>
                  )}
                </div>
              )}
              {profile.id === "vanilla" && <div className="profile-protected-note"><Shield size={13} />{label("profilesVanillaProtected")}</div>}
              <div className="panel-corner" aria-hidden="true" />
            </article>
          ))}
        </section>
      )}

      <p className="loader-method-note"><Shield size={14} />{label("profilesIsolationNote")}</p>
      <p className="loader-method-note"><Shield size={14} />{label("profilesDeploymentNote")}</p>
      {notice && <div className="loader-toast success" role="status"><CheckCircle2 size={16} />{notice}</div>}
      {error && <div className="loader-toast error" role="alert"><X size={16} /><div><strong>{label("profilesOperationError")}</strong><p>{error}</p></div></div>}

      {formOpen && createPortal(
        <div className="modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.target === event.currentTarget && busy === null) setFormOpen(false); }}>
          <section className="panel profile-form-modal" role="dialog" aria-modal="true" aria-labelledby="profile-form-title">
            <div className="panel-topline"><span className="panel-index">{label(editing ? "profilesRename" : "profilesCreate")}</span><button className="icon-button" type="button" aria-label={label("profilesCancel")} onClick={() => setFormOpen(false)} disabled={busy !== null}><X size={17} /></button></div>
            <div className="import-review-heading"><div className="readout-icon"><FolderCog size={21} /></div><div><h2 id="profile-form-title">{label(editing ? "profilesEditTitle" : "profilesCreateTitle")}</h2><p>{label("profilesIsolationNote")}</p></div></div>
            <label className="import-field"><span>{label("profilesName")}</span><input value={name} maxLength={48} onChange={(event) => setName(event.target.value)} autoFocus /></label>
            <label className="import-field"><span>{label("profilesDescription")}</span><textarea value={description} maxLength={500} rows={3} onChange={(event) => setDescription(event.target.value)} /></label>
            {!editing && (
              <label className="profile-copy-toggle"><input type="checkbox" checked={copyMods} onChange={(event) => setCopyMods(event.target.checked)} /><span><strong>{label("profilesCopyMods")}</strong><small>{label("profilesCopyModsHint")} {workspace?.profiles.find((profile) => profile.id === copyFromProfileId)?.name ?? label("modsNoProfile")}</small></span></label>
            )}
            <div className="import-modal-actions">
              <button className="industrial-button" type="button" disabled={busy !== null} onClick={() => setFormOpen(false)}>{label("profilesCancel")}</button>
              <button className="industrial-button primary" type="button" disabled={busy !== null || !name.trim()} onClick={() => void saveProfile()}>
                {busy === "create" || busy === "update" ? <span className="pixel-progress" /> : <CheckCircle2 size={15} />}
                {label(editing ? "profilesSave" : "profilesCreateSubmit")}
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
