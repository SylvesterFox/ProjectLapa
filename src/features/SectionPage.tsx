import { motion } from "framer-motion";
import type { ApplicationStatus, LoaderStatus, ModWorkspace, PageId, RuntimeState } from "../types/application";
import type { TranslationKey } from "../i18n/translations";
import { GameSetup } from "./game/GameSetup";
import { LoaderControl } from "./loaders/LoaderControl";
import { ModManager } from "./mods/ModManager";
import { ProfileManager } from "./profiles/ProfileManager";
import { Downloads } from "./downloads/Downloads";

interface SectionPageProps {
  page: Exclude<PageId, "overview">;
  runtime: RuntimeState;
  label: (key: TranslationKey) => string;
  isSavingLanguage: boolean;
  languageError: boolean;
  onLanguageChange: (language: "en" | "ru") => void;
  onStatusChange: (status: ApplicationStatus) => void;
  loaderStatus: LoaderStatus | null;
  onLoaderStatusChange: (status: LoaderStatus) => void;
  modWorkspace: ModWorkspace | null;
  onModWorkspaceChange: (workspace: ModWorkspace) => void;
  onNavigateToMods: (profileId: string) => void;
}

type SettingsPanelProps = Pick<
  SectionPageProps,
  "runtime" | "label" | "isSavingLanguage" | "languageError" | "onLanguageChange"
>;

const sections: Record<Exclude<PageId, "overview" | "settings" | "downloads">, { title: TranslationKey; body: TranslationKey; code: string }> = {
  mods: { title: "sectionModsTitle", body: "sectionModsBody", code: "MOD INVENTORY" },
  loaders: { title: "sectionLoadersTitle", body: "sectionLoadersBody", code: "LOADER PROVIDERS" },
  profiles: { title: "sectionProfilesTitle", body: "sectionProfilesBody", code: "BUILD PROFILES" },
  game: { title: "sectionGameTitle", body: "sectionGameBody", code: "GAME DETECTION" },
};

export function SectionPage({ page, runtime, label, isSavingLanguage, languageError, onLanguageChange, onStatusChange, loaderStatus, onLoaderStatusChange, modWorkspace, onModWorkspaceChange, onNavigateToMods }: SectionPageProps) {
  if (page === "downloads") {
    return (
      <motion.div
        className="page-content section-page"
        initial={{ opacity: 0, y: 8 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ duration: 0.24, ease: "easeOut" }}
      >
        <div className="page-heading">
          <div>
            <div className="eyebrow"><span className="eyebrow-square" /> {label("downloadsPhaseLabel")}</div>
            <h1>{label("sectionDownloadsTitle")}</h1>
            <p>{label("sectionDownloadsBody")}</p>
          </div>
          <div className="heading-coordinate">UNKNOWN<br /><span>LOCAL / CATALOGUE</span></div>
        </div>
        <Downloads
          label={label}
          initialProfileId={modWorkspace?.selectedProfileId}
          onWorkspaceChange={onModWorkspaceChange}
        />
      </motion.div>
    );
  }
  const config = page === "settings" ? undefined : sections[page];

  return (
    <motion.div
      className="page-content section-page"
      initial={{ opacity: 0, y: 8 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.24, ease: "easeOut" }}
    >
      <div className="page-heading">
        <div>
          <div className="eyebrow"><span className="eyebrow-square" /> {label(page === "loaders" ? "loaderPhaseLabel" : page === "game" ? "gamePhaseLabel" : page === "mods" ? "modsPhaseLabel" : page === "profiles" ? "profilesPhaseLabel" : "foundationLabel")}</div>
          <h1>{config ? label(config.title) : label("sectionSettingsTitle")}</h1>
          <p>{config ? label(config.body) : label("sectionSettingsBody")}</p>
        </div>
        <div className="heading-coordinate">UNKNOWN<br /><span>LOCAL / CONTROL</span></div>
      </div>

      {config ? (
        page === "game" ? (
          <GameSetup runtime={runtime} label={label} onSaved={onStatusChange} />
        ) : page === "loaders" ? (
          <LoaderControl initialStatus={loaderStatus} label={label} onStatusChange={onLoaderStatusChange} />
        ) : page === "mods" ? (
          <ModManager label={label} initialProfileId={modWorkspace?.selectedProfileId} onWorkspaceChange={onModWorkspaceChange} />
        ) : page === "profiles" ? (
          <ProfileManager label={label} loaderStatus={loaderStatus} onNavigateToMods={onNavigateToMods} onWorkspaceChange={onModWorkspaceChange} />
        ) : (
          <div />
        )
      ) : (
        <SettingsPanel
          runtime={runtime}
          label={label}
          isSavingLanguage={isSavingLanguage}
          languageError={languageError}
          onLanguageChange={onLanguageChange}
        />
      )}
    </motion.div>
  );
}

function SettingsPanel({ runtime, label, isSavingLanguage, languageError, onLanguageChange }: SettingsPanelProps) {
  const connected = runtime.kind === "connected";
  const status = connected ? runtime.status : null;

  return (
    <section className="settings-layout">
      <article className="panel settings-panel">
        <div className="panel-topline">
          <span className="panel-index">01 / LOCAL PREFERENCES</span>
          <span className="panel-symbol">EN / RU</span>
        </div>
        <label className="setting-row" htmlFor="language-select">
          <span>
            <strong>{label("language")}</strong>
            <small>{isSavingLanguage ? label("languageSaving") : connected ? label("sectionSettingsBody") : label("desktopRequired")}</small>
          </span>
          <select
            id="language-select"
            value={status?.language ?? "en"}
            disabled={!connected || isSavingLanguage}
            onChange={(event) => onLanguageChange(event.target.value as "en" | "ru")}
          >
            <option value="en">{label("english")}</option>
            <option value="ru">{label("russian")}</option>
          </select>
        </label>
        {languageError && <p className="inline-error" role="alert">{label("languageSaveFailed")}</p>}
        <div className="panel-corner" aria-hidden="true" />
      </article>

      <article className="panel settings-panel system-info-panel">
        <div className="panel-topline">
          <span className="panel-index">02 / APPLICATION</span>
          <span className={`state-chip${connected ? " state-chip-online" : " state-chip-muted"}`}><span className="chip-dot" />{connected ? label("databaseOnline") : label("statusOffline")}</span>
        </div>
        <InfoRow label={label("applicationVersion")} value={status?.appVersion ?? "—"} />
        <InfoRow label={label("applicationData")} value={status?.appDataDir ?? "—"} />
        <InfoRow label={label("databaseState")} value={status?.databaseReady ? label("databaseOnline") : "—"} />
        <InfoRow label={label("databaseSchema")} value={status ? String(status.schemaVersion) : "—"} />
        <div className="panel-corner" aria-hidden="true" />
      </article>
    </section>
  );
}

function InfoRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="data-row info-row">
      <span>{label}</span>
      <span className="data-value">{value}</span>
    </div>
  );
}
