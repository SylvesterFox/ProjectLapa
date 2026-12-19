import { useEffect, useMemo, useState } from "react";
import { AlertTriangle, CheckCircle2, Download, ExternalLink, Info, PackageOpen, RefreshCw, Search, ShieldCheck, Users } from "lucide-react";
import type { TranslationKey } from "../../i18n/translations";
import type { FeaturedModRelease, ModWorkspace } from "../../types/application";
import { getFeaturedModRelease, installFeaturedMod, isDesktopRuntimeAvailable, loadModWorkspace } from "../../services/desktop";

interface DownloadsProps {
  label: (key: TranslationKey) => string;
  initialProfileId?: string;
  onWorkspaceChange: (workspace: ModWorkspace) => void;
}

type CatalogueTab = "popular" | "nexus";
type ModCategory = "all" | "multiplayer" | "gameplay" | "quality" | "tools";

const categories: { id: ModCategory; label: TranslationKey }[] = [
  { id: "all", label: "downloadsCategoryAll" },
  { id: "multiplayer", label: "downloadsCategoryMultiplayer" },
  { id: "gameplay", label: "downloadsCategoryGameplay" },
  { id: "quality", label: "downloadsCategoryQuality" },
  { id: "tools", label: "downloadsCategoryTools" },
];

const catalogue = [
  {
    id: "casualties-together",
    name: "Casualties Together",
    category: "multiplayer" as const,
    descriptionKey: "downloadsTogetherDescription" as const,
    author: "Casualties Together Team",
    repository: "https://github.com/creaturefeaturelarry/casualties-together",
  },
];

export function Downloads({ label, initialProfileId, onWorkspaceChange }: DownloadsProps) {
  const desktopAvailable = isDesktopRuntimeAvailable();
  const [tab, setTab] = useState<CatalogueTab>("popular");
  const [category, setCategory] = useState<ModCategory>("all");
  const [search, setSearch] = useState("");
  const [nexusSearch, setNexusSearch] = useState("");
  const [workspace, setWorkspace] = useState<ModWorkspace | null>(null);
  const [release, setRelease] = useState<FeaturedModRelease | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  async function refreshCatalogue(profileId?: string) {
    if (!desktopAvailable) return;
    setLoading(true);
    setError(null);
    try {
      const [workspaceResult, releaseResult] = await Promise.allSettled([
        loadModWorkspace(profileId),
        getFeaturedModRelease(),
      ]);
      if (workspaceResult.status === "fulfilled") {
        setWorkspace(workspaceResult.value);
        onWorkspaceChange(workspaceResult.value);
      } else {
        throw workspaceResult.reason;
      }
      if (releaseResult.status === "fulfilled") {
        setRelease(releaseResult.value);
      } else {
        setRelease(null);
        setError(releaseResult.reason instanceof Error ? releaseResult.reason.message : String(releaseResult.reason));
      }
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void refreshCatalogue(initialProfileId);
    // Load the current release and profile when this page is first opened.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [desktopAvailable, initialProfileId]);

  const visibleMods = useMemo(() => {
    const query = search.trim().toLocaleLowerCase();
    return catalogue.filter((mod) => {
      const matchesCategory = category === "all" || mod.category === category;
      const text = `${mod.name} ${mod.author} ${mod.category}`.toLocaleLowerCase();
      return matchesCategory && (!query || text.includes(query));
    });
  }, [category, search]);

  const installed = workspace?.mods.some((mod) =>
    mod.source === "github" && mod.name.toLocaleLowerCase() === "casualties together",
  ) ?? false;

  async function install(modId: string) {
    if (modId !== "casualties-together" || !release || !workspace) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const next = await installFeaturedMod({
        profileId: workspace.selectedProfileId,
        expectedTag: release.tag,
        expectedSha256: release.sha256,
      });
      setWorkspace(next);
      onWorkspaceChange(next);
      setNotice(label("downloadsInstallSuccess"));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(false);
    }
  }

  const releaseDate = release?.publishedAt
    ? new Date(release.publishedAt).toLocaleDateString()
    : "—";

  return (
    <div className="downloads-layout">
      <section className="panel downloads-toolbar">
        <div className="downloads-tabs" role="tablist" aria-label={label("downloadsTabsLabel")}>
          <button type="button" role="tab" aria-selected={tab === "popular"} className={tab === "popular" ? "is-selected" : ""} onClick={() => setTab("popular")}>
            <PackageOpen size={15} />{label("downloadsPopularTab")}
          </button>
          <button type="button" role="tab" aria-selected={tab === "nexus"} className={tab === "nexus" ? "is-selected" : ""} onClick={() => setTab("nexus")}>
            <Search size={15} />{label("downloadsNexusTab")}
            <span className="downloads-stub-badge">{label("downloadsStubBadge")}</span>
          </button>
        </div>
        <label className="library-profile-select downloads-profile-select">
          <span className="micro-label">{label("downloadsTargetProfile")}</span>
          <select
            value={workspace?.selectedProfileId ?? ""}
            disabled={!workspace || busy}
            onChange={(event) => void refreshCatalogue(event.target.value)}
          >
            {workspace?.profiles.map((profile) => (
              <option value={profile.id} key={profile.id}>{profile.name}{profile.active ? ` · ${label("profilesActiveShort")}` : ""}</option>
            ))}
          </select>
        </label>
        <div className="panel-corner" aria-hidden="true" />
      </section>

      {!desktopAvailable ? (
        <div className="library-empty"><PackageOpen size={26} /><p>{label("desktopRequired")}</p></div>
      ) : tab === "popular" ? (
        <>
          <section className="downloads-categories" aria-label={label("downloadsCategoriesLabel")}>
            {categories.map((item) => {
              const count = item.id === "all" ? catalogue.length : catalogue.filter((mod) => mod.category === item.id).length;
              return (
                <button type="button" key={item.id} className={`category-chip${category === item.id ? " is-selected" : ""}`} onClick={() => setCategory(item.id)}>
                  {label(item.label)}<span>{count}</span>
                </button>
              );
            })}
            <label className="mod-search downloads-search"><Search size={16} /><input value={search} onChange={(event) => setSearch(event.target.value)} placeholder={label("downloadsSearchPopular")} /></label>
          </section>

          {loading && !release ? (
            <div className="library-empty"><span className="pixel-progress" /><p>{label("downloadsCheckingRelease")}</p></div>
          ) : visibleMods.length ? (
            <section className="featured-mod-list">
              {visibleMods.map((mod) => (
                <article className="panel featured-mod-card" key={mod.id}>
                  <div className="featured-mod-art"><Users size={26} strokeWidth={1.5} /><span>CU / CO-OP</span></div>
                  <div className="featured-mod-content">
                    <div className="featured-mod-heading">
                      <div><span className="eyebrow"><span className="eyebrow-square" />{label("downloadsFeatured")}</span><h2>{mod.name}</h2></div>
                      <span className="state-chip state-chip-online"><span className="chip-dot" />{label("downloadsGithubSource")}</span>
                    </div>
                    <p className="featured-mod-description">{label(mod.descriptionKey)}</p>
                    <div className="featured-mod-meta">
                      <span>{label("modsAuthor")}: <strong>{mod.author}</strong></span>
                      <span>{label("downloadsCategory")}: <strong>{label("downloadsCategoryMultiplayer")}</strong></span>
                      <span>{label("downloadsRelease")}: <strong>{release ? `v${release.version}` : "—"}</strong></span>
                      <span>{label("downloadsCompatibility")}: <strong>{release?.compatibility ?? "—"}</strong></span>
                    </div>
                    {release && (
                      <details className="downloads-release-details">
                        <summary>{label("downloadsReleaseDetails")}</summary>
                        <div className="downloads-release-facts">
                          <span>{label("downloadsPackageFile")}<code>{release.assetName}</code></span>
                          <span>{label("downloadsPackageSize")}<code>{formatSize(release.size)}</code></span>
                          <span>{label("downloadsPublished")}<code>{releaseDate}</code></span>
                          <span>{label("downloadsVerifiedSha")}<code>{release.sha256}</code></span>
                        </div>
                      </details>
                    )}
                    <div className="featured-mod-actions">
                      <button className="industrial-button primary" type="button" disabled={!release || loading || busy || installed || !workspace} onClick={() => void install(mod.id)}>
                        {busy ? <span className="pixel-progress" /> : <Download size={15} />}
                        {busy ? label("downloadsInstalling") : installed ? label("downloadsAlreadyInstalled") : label("downloadsInstallToProfile")}
                      </button>
                      <a className="downloads-source-link" href={mod.repository} target="_blank" rel="noreferrer"><ExternalLink size={14} />{label("downloadsOpenSource")}</a>
                    </div>
                    <div className="downloads-install-note"><Info size={14} /><span>{label("downloadsProfileInstallNote")}</span></div>
                  </div>
                  <div className="panel-corner" aria-hidden="true" />
                </article>
              ))}
            </section>
          ) : (
            <div className="library-empty"><Search size={25} /><p>{label("downloadsCategoryEmpty")}</p></div>
          )}
          <div className="downloads-integrity-note"><ShieldCheck size={15} /><span>{label("downloadsIntegrityNote")}</span></div>
        </>
      ) : (
        <section className="panel nexus-placeholder">
          <div className="nexus-placeholder-icon"><Search size={22} /></div>
          <span className="eyebrow"><span className="eyebrow-square" />{label("downloadsNexusTab")}</span>
          <h2>{label("downloadsNexusTitle")}</h2>
          <p>{label("downloadsNexusBody")}</p>
          <label className="mod-search nexus-search"><Search size={16} /><input value={nexusSearch} onChange={(event) => setNexusSearch(event.target.value)} placeholder={label("downloadsNexusSearchPlaceholder")} /></label>
          <button className="industrial-button" type="button" disabled><Search size={14} />{label("downloadsNexusSearchButton")}</button>
          <div className="nexus-placeholder-message"><AlertTriangle size={15} /><span>{label("downloadsNexusUnavailable")}</span></div>
          <div className="panel-corner" aria-hidden="true" />
        </section>
      )}

      {notice && <div className="loader-toast success" role="status"><CheckCircle2 size={16} />{notice}</div>}
      {error && <div className="loader-toast error" role="alert"><AlertTriangle size={16} /><div><strong>{label("downloadsErrorTitle")}</strong><p>{error}</p><button className="text-action" type="button" onClick={() => void refreshCatalogue(workspace?.selectedProfileId)}><RefreshCw size={13} />{label("retry")}</button></div></div>}
    </div>
  );
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }
  return `${value.toFixed(value >= 10 ? 0 : 1)} ${units[unitIndex]}`;
}
