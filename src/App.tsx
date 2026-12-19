import { useCallback, useEffect, useMemo, useState } from "react";
import { AnimatePresence } from "framer-motion";
import { ChevronDown, Radio } from "lucide-react";
import { Sidebar } from "./components/Sidebar";
import { Overview } from "./features/overview/Overview";
import { SectionPage } from "./features/SectionPage";
import { translate, type Locale, type TranslationKey } from "./i18n/translations";
import { loadApplicationStatus, loadLoaderStatus, loadModWorkspace, saveLanguage } from "./services/desktop";
import type { LoaderStatus, ModWorkspace, PageId, RuntimeState } from "./types/application";

export default function App() {
  const [activePage, setActivePage] = useState<PageId>("overview");
  const [runtime, setRuntime] = useState<RuntimeState>({ kind: "checking" });
  const [loaderStatus, setLoaderStatus] = useState<LoaderStatus | null>(null);
  const [modWorkspace, setModWorkspace] = useState<ModWorkspace | null>(null);
  const [locale, setLocale] = useState<Locale>("en");
  const [isSavingLanguage, setIsSavingLanguage] = useState(false);
  const [languageError, setLanguageError] = useState(false);

  const label = useCallback((key: TranslationKey) => translate(locale, key), [locale]);

  const refreshStatus = useCallback(async () => {
    setRuntime({ kind: "checking" });
    try {
      const status = await loadApplicationStatus();
      setLocale(status.language);
      setRuntime({ kind: "connected", status });
      try {
        setLoaderStatus(await loadLoaderStatus());
      } catch {
        setLoaderStatus(null);
      }
      try {
        setModWorkspace(await loadModWorkspace());
      } catch {
        setModWorkspace(null);
      }
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      setRuntime(message.includes("desktop runtime is unavailable") ? { kind: "unavailable" } : { kind: "error", message });
    }
  }, []);

  useEffect(() => {
    void refreshStatus();
  }, [refreshStatus]);

  const connectedStatus = runtime.kind === "connected" ? runtime.status : null;
  const pageTitle = useMemo(() => {
    const keys: Record<PageId, TranslationKey> = {
      overview: "navOverview",
      mods: "navMods",
      downloads: "navDownloads",
      loaders: "navLoaders",
      profiles: "navProfiles",
      game: "navGame",
      settings: "navSettings",
    };
    return label(keys[activePage]);
  }, [activePage, label]);

  async function handleLanguageChange(language: Locale) {
    if (runtime.kind !== "connected") return;
    setIsSavingLanguage(true);
    setLanguageError(false);
    try {
      const status = await saveLanguage(language);
      setRuntime({ kind: "connected", status });
      setLocale(status.language);
    } catch {
      setLanguageError(true);
    } finally {
      setIsSavingLanguage(false);
    }
  }

  return (
    <div className="app-shell">
      <Sidebar activePage={activePage} runtime={runtime} loaderStatus={loaderStatus} modWorkspace={modWorkspace} label={label} onNavigate={setActivePage} />
      <main className="main-stage">
        <header className="topbar">
          <div className="breadcrumb"><span>UNKNOWN</span><ChevronDown size={13} /><strong>{pageTitle}</strong></div>
          <div className="topbar-meta">
            <span className="topbar-location">LOCAL NODE / 01</span>
            <span className="topbar-separator" />
            <span className={`runtime-indicator${connectedStatus?.databaseReady ? " is-online" : ""}`}>
              <Radio size={14} />
              {runtime.kind === "connected" ? label("statusReady") : runtime.kind === "checking" ? label("statusChecking") : runtime.kind === "unavailable" ? label("statusOffline") : label("statusError")}
            </span>
          </div>
        </header>

        <div className="content-scroll">
          <AnimatePresence mode="wait" initial={false}>
            {activePage === "overview" ? (
              <Overview
                key="overview"
                runtime={runtime}
                loaderStatus={loaderStatus}
                modWorkspace={modWorkspace}
                label={label}
                onNavigate={setActivePage}
                onRetry={() => void refreshStatus()}
              />
            ) : (
              <SectionPage
                key={activePage}
                page={activePage}
                runtime={runtime}
                label={label}
                isSavingLanguage={isSavingLanguage}
                languageError={languageError}
                onLanguageChange={(language) => void handleLanguageChange(language)}
                onStatusChange={(status) => setRuntime({ kind: "connected", status })}
                loaderStatus={loaderStatus}
                onLoaderStatusChange={setLoaderStatus}
                modWorkspace={modWorkspace}
                onModWorkspaceChange={setModWorkspace}
                onNavigateToMods={() => setActivePage("mods")}
              />
            )}
          </AnimatePresence>
        </div>

        <footer className="statusbar">
          <div className="statusbar-left"><span className="statusbar-mark" /> CU / ENVIRONMENT MONITOR</div>
          <div className="statusbar-right"><span>{runtime.kind === "connected" ? `BUILD ${runtime.status.appVersion}` : "BUILD —"}</span><span className="statusbar-divider" />{runtime.kind === "connected" ? `DB SCHEMA ${runtime.status.schemaVersion}` : "DB SCHEMA —"}</div>
        </footer>
      </main>
    </div>
  );
}
