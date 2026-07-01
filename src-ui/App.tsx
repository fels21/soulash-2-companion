import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Database,
  FileSearch,
  FolderOpen,
  Hammer,
  Loader2,
  MapPin,
  RefreshCw,
  Search,
  Settings,
  ShieldAlert,
  SlidersHorizontal,
  Star,
  Users,
  X,
} from "lucide-react";
import { FormEvent, useEffect, useRef, useState } from "react";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

type CraftStatus =
  | "candidate_by_explicit_crafter_unconfirmed"
  | "candidate_by_skill_and_level_unconfirmed"
  | "candidate_by_skill_unconfirmed"
  | "insufficient_skill_level"
  | "missing_skill"
  | "missing_crafter_role"
  | "missing_recipe_milestone"
  | "unknown_requirements"
  | "no_known_npc_data";

type CraftResult = {
  item_id: string;
  item_name: string | null;
  recipe_id: string;
  npc_alias: string | null;
  npc_display_name: string | null;
  npc_location: NpcLocationHint | null;
  status: CraftStatus;
  required_skill_id: string | null;
  required_skill_level: number | null;
  npc_skill_level: number | null;
  matched_skill_ids: string[];
  missing_skill_ids: string[];
  evidence: string[];
  unmet_requirements: string[];
};

type NpcLocationHint = {
  label: string;
  area_id: string | null;
  x: number | null;
  y: number | null;
  semantic_kind: string;
  semantic_status: string;
  raw_fields: string[];
  status: string;
};

type CraftSearchReport = {
  status: string;
  query: string;
  matched_recipes: number;
  known_npcs: number;
  persisted_results: number;
  results: CraftResult[];
  note: string;
};

type CraftRulesReport = {
  status: string;
  recipe_requirements: number;
  recipes_with_requirements: number;
  known_npcs: number;
  npc_skill_rows: number;
  crafter_recipe_candidates: number;
  producer_entry_candidates: number;
  unknown_mod_priority_sources: number;
  blockers: string[];
  note: string;
};

type CrafterReport = {
  status: string;
  total_tokens: number;
  distinct_tokens: number;
  matching_recipe_tokens: number;
  matching_item_tokens: number;
  numeric_tokens: number;
  unresolved_tokens: number;
  npcs_with_static_matches: number;
  blockers: string[];
  note: string;
};

type IndexReport = {
  static_index: {
    indexed_entities: number;
    searched_files: number;
    warnings: string[];
  };
  save_index: {
    known_npcs: number;
    npc_skills: number;
    npc_locations: number;
    game_version: string | null;
  };
  craft_rules: CraftRulesReport;
  crafter: CrafterReport;
};

type SaveRefreshReport = {
  save_index: IndexReport["save_index"];
  craft_rules: CraftRulesReport;
  crafter: CrafterReport;
  save_database: string;
};

type DiagnosticsReport = {
  craft_rules: CraftRulesReport;
  crafter: CrafterReport;
};

type AppConfig = {
  game_path?: string | null;
  save_path?: string | null;
  query?: string | null;
  always_on_top?: boolean | null;
  sync_mode?: "manual" | "watcher_paused" | null;
};

type AppEnvironment = {
  mode: string;
  static_database: string;
  save_database: string;
  config_path: string;
};

type SaveEntry = {
  path: string;
  entry_kind: "file" | "directory" | "other";
  size: number;
  modified_unix_seconds: number | null;
  status: string;
};

type SaveListReport = {
  root: string;
  entries: SaveEntry[];
};

type CraftableCatalogItem = {
  item_id: string;
  item_name: string | null;
  category: string;
  skill_id: string | null;
  required_level: number | null;
  craft_time: number | null;
  tool_count: number;
  resource_count: number | null;
};

type CraftableCatalogReport = {
  status: string;
  total_items: number;
  categories: Array<{ category: string; item_count: number }>;
  skills: Array<{ skill_id: string; item_count: number }>;
  items: CraftableCatalogItem[];
  note: string;
};

const defaultGamePath = "";
const defaultSavePath = "";
const storageKeys = {
  gamePath: "soulash-companion.gamePath",
  savePath: "soulash-companion.savePath",
  query: "soulash-companion.query",
  recentSearches: "soulash-companion.recentSearches",
  favoriteNpcs: "soulash-companion.favoriteNpcs",
  favoriteObjects: "soulash-companion.favoriteObjects",
  alwaysOnTop: "soulash-companion.alwaysOnTop",
};

type BusyStep = {
  key: string;
  label: string;
};

const indexSteps: BusyStep[] = [
  { key: "prepare", label: "Preparing index" },
  { key: "core", label: "Indexing game data" },
  { key: "save", label: "Copying safe save snapshot" },
  { key: "rules", label: "Calculating diagnostics" },
  { key: "ready", label: "Ready" },
];

export function App() {
  const [gamePath, setGamePath] = useState(() => localStorage.getItem(storageKeys.gamePath) ?? defaultGamePath);
  const [savePath, setSavePath] = useState(() => localStorage.getItem(storageKeys.savePath) ?? defaultSavePath);
  const [query, setQuery] = useState(() => localStorage.getItem(storageKeys.query) ?? "Bastard Sword");
  const [indexReport, setIndexReport] = useState<IndexReport | null>(null);
  const [diagnostics, setDiagnostics] = useState<DiagnosticsReport | null>(null);
  const [searchReport, setSearchReport] = useState<CraftSearchReport | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [busyStep, setBusyStep] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [lastSyncAt, setLastSyncAt] = useState<string | null>(null);
  const [includeRejected, setIncludeRejected] = useState(false);
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const [environment, setEnvironment] = useState<AppEnvironment | null>(null);
  const [selectedResultKey, setSelectedResultKey] = useState<string | null>(null);
  const [recentSearches, setRecentSearches] = useState<string[]>(() => readStringList(storageKeys.recentSearches));
  const [favoriteNpcs, setFavoriteNpcs] = useState<string[]>(() => readStringList(storageKeys.favoriteNpcs));
  const [favoriteObjects, setFavoriteObjects] = useState<string[]>(() => readStringList(storageKeys.favoriteObjects));
  const [saveEntries, setSaveEntries] = useState<SaveEntry[]>([]);
  const [saveRoot, setSaveRoot] = useState<string | null>(null);
  const [npcFilter, setNpcFilter] = useState("");
  const [skillFilter, setSkillFilter] = useState("");
  const [minimumLevel, setMinimumLevel] = useState("");
  const [statusFilter, setStatusFilter] = useState("all");
  const [locationFilter, setLocationFilter] = useState("all");
  const [selectedZone, setSelectedZone] = useState<string | null>(null);
  const [alwaysOnTop, setAlwaysOnTop] = useState(() => localStorage.getItem(storageKeys.alwaysOnTop) === "true");
  const [catalog, setCatalog] = useState<CraftableCatalogReport | null>(null);
  const [catalogText, setCatalogText] = useState("");
  const [catalogCategory, setCatalogCategory] = useState("all");
  const [catalogSkill, setCatalogSkill] = useState("all");
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  const activeRules = diagnostics?.craft_rules ?? indexReport?.craft_rules ?? null;
  const activeCrafter = diagnostics?.crafter ?? indexReport?.crafter ?? null;
  const isTauri = Boolean(window.__TAURI_INTERNALS__);
  const filteredResults = filterResults(searchReport?.results ?? [], {
    npcFilter,
    skillFilter,
    minimumLevel,
    statusFilter,
    locationFilter,
    selectedZone,
  });
  const selectedResult = filteredResults.find((result, index) => resultKey(result, index) === selectedResultKey) ?? filteredResults[0] ?? null;
  const selectedNpcResults = selectedResult
    ? filteredResults.filter((result) => result.npc_alias === selectedResult.npc_alias) ?? []
    : [];
  const zoneGroups = buildZoneGroups(filteredResults);
  const selectedZoneGroup = selectedZone ? zoneGroups.find((zone) => zone.label === selectedZone) ?? null : null;
  const filteredCatalog = filterCatalog(catalog?.items ?? [], catalogText, catalogCategory, catalogSkill).slice(0, 250);

  useEffect(() => {
    void loadInitialConfig();
  }, []);

  useEffect(() => {
    persistOptionalString(storageKeys.gamePath, gamePath);
  }, [gamePath]);

  useEffect(() => {
    persistOptionalString(storageKeys.savePath, savePath);
  }, [savePath]);

  useEffect(() => {
    persistOptionalString(storageKeys.query, query);
  }, [query]);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (!(event.ctrlKey || event.metaKey)) {
        return;
      }
      if (event.key.toLocaleLowerCase() === "k") {
        event.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      }
      if (event.key.toLocaleLowerCase() === "i" && !busy) {
        event.preventDefault();
        void runIndex();
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [busy, gamePath, savePath, query, includeRejected]);

  async function loadInitialConfig() {
    try {
      setEnvironment(await callBackend<AppEnvironment>("app_environment"));
      const config = await callBackend<AppConfig>("load_config");
      if (config.game_path) {
        setGamePath(config.game_path);
      }
      if (config.save_path) {
        setSavePath(config.save_path);
      }
      if (config.query) {
        setQuery(config.query);
      }
      if (typeof config.always_on_top === "boolean") {
        setAlwaysOnTop(config.always_on_top);
        void applyAlwaysOnTop(config.always_on_top);
      }
    } catch (caught) {
      setError(String(caught));
    }
  }

  async function runIndex() {
    setBusy("index");
    setBusyStep("prepare");
    setError(null);
    try {
      scheduleIndexSteps();
      const report = await callBackend<IndexReport>("index_paths", {
        gamePath,
        savePath,
      });
      setBusyStep("ready");
      setIndexReport(report);
      setDiagnostics({ craft_rules: report.craft_rules, crafter: report.crafter });
      setLastSyncAt(new Date().toLocaleTimeString());
      await saveCurrentConfig();
      if (query.trim()) {
        await runSearch(undefined, includeRejected);
      }
    } catch (caught) {
      setError(String(caught));
    } finally {
      setBusy(null);
      setBusyStep(null);
    }
  }

  async function runDiagnostics() {
    setBusy("diagnostics");
    setBusyStep("rules");
    setError(null);
    try {
      setDiagnostics(await callBackend<DiagnosticsReport>("diagnose_craft"));
    } catch (caught) {
      setError(String(caught));
    } finally {
      setBusy(null);
      setBusyStep(null);
    }
  }

  async function refreshSaveOnly() {
    setBusy("sync");
    setBusyStep("snapshot");
    setError(null);
    try {
      window.setTimeout(() => setBusyStep((current) => (current === "snapshot" ? "save" : current)), 400);
      window.setTimeout(() => setBusyStep((current) => (current === "save" ? "rules" : current)), 1200);
      const report = await callBackend<SaveRefreshReport>("refresh_save", { savePath });
      setBusyStep("ready");
      setDiagnostics({ craft_rules: report.craft_rules, crafter: report.crafter });
      setIndexReport((current) =>
        current
          ? {
              ...current,
              save_index: report.save_index,
              craft_rules: report.craft_rules,
              crafter: report.crafter,
            }
          : current,
      );
      setLastSyncAt(new Date().toLocaleTimeString());
      await saveCurrentConfig();
      if (query.trim()) {
        await runSearch(undefined, includeRejected);
      }
    } catch (caught) {
      setError(String(caught));
    } finally {
      setBusy(null);
      setBusyStep(null);
    }
  }

  async function listSaves() {
    setBusy("saves");
    setBusyStep("saves");
    setError(null);
    try {
      const report = await callBackend<SaveListReport>("list_saves_near", { savePath });
      setSaveRoot(report.root);
      setSaveEntries(report.entries.filter((entry) => entry.entry_kind === "directory"));
    } catch (caught) {
      setError(String(caught));
    } finally {
      setBusy(null);
      setBusyStep(null);
    }
  }

  async function loadCatalog() {
    setBusy("catalog");
    setBusyStep("catalog");
    setError(null);
    try {
      setCatalog(await callBackend<CraftableCatalogReport>("list_craftables"));
    } catch (caught) {
      setError(String(caught));
    } finally {
      setBusy(null);
      setBusyStep(null);
    }
  }

  async function runSearch(event?: FormEvent, includeAll = includeRejected) {
    event?.preventDefault();
    if (!query.trim()) {
      return;
    }
    setBusy("search");
    setBusyStep("search");
    setError(null);
    try {
      setSearchReport(
        await callBackend<CraftSearchReport>("search_craft", {
          query: query.trim(),
          onlyActionable: !includeAll,
        }),
      );
      rememberSearch(query.trim());
      await saveCurrentConfig();
    } catch (caught) {
      setError(String(caught));
    } finally {
      setBusy(null);
      setBusyStep(null);
    }
  }

  function scheduleIndexSteps() {
    window.setTimeout(() => setBusyStep((current) => (current === "prepare" ? "core" : current)), 300);
    window.setTimeout(() => setBusyStep((current) => (current === "core" ? "save" : current)), 1800);
    window.setTimeout(() => setBusyStep((current) => (current === "save" ? "rules" : current)), 3200);
  }

  function clearStoredPaths() {
    localStorage.removeItem(storageKeys.gamePath);
    localStorage.removeItem(storageKeys.savePath);
    setGamePath(defaultGamePath);
    setSavePath(defaultSavePath);
    void saveConfig({ game_path: null, save_path: null, query });
  }

  async function choosePath(kind: "game" | "save") {
    if (!isTauri) {
      setError("Folder picker is only available inside Tauri. In browser dev mode, use the typed path.");
      return;
    }
    const selected = await open({ directory: true, multiple: false, title: kind === "game" ? "Select Soulash 2 installation" : "Select Soulash 2 save" });
    if (typeof selected !== "string") {
      return;
    }
    if (kind === "game") {
      setGamePath(selected);
      await saveConfig({ game_path: selected, save_path: savePath, query });
    } else {
      setSavePath(selected);
      await saveConfig({ game_path: gamePath, save_path: selected, query });
    }
  }

  async function saveCurrentConfig() {
    await saveConfig({ game_path: gamePath, save_path: savePath, query, always_on_top: alwaysOnTop, sync_mode: "manual" });
  }

  async function saveConfig(config: AppConfig) {
    const fullConfig: AppConfig = {
      game_path: config.game_path === undefined ? gamePath : config.game_path,
      save_path: config.save_path === undefined ? savePath : config.save_path,
      query: config.query === undefined ? query : config.query,
      always_on_top: config.always_on_top === undefined ? alwaysOnTop : config.always_on_top,
      sync_mode: config.sync_mode === undefined ? "manual" : config.sync_mode,
    };
    persistOptionalString(storageKeys.gamePath, fullConfig.game_path);
    persistOptionalString(storageKeys.savePath, fullConfig.save_path);
    persistOptionalString(storageKeys.query, fullConfig.query);
    localStorage.setItem(storageKeys.alwaysOnTop, String(fullConfig.always_on_top ?? alwaysOnTop));
    try {
      await callBackend<null>("save_config", { config: fullConfig });
    } catch {
      // localStorage remains the browser-dev fallback.
    }
  }

  function toggleRejected(nextValue: boolean) {
    setIncludeRejected(nextValue);
    if (searchReport && query.trim()) {
      void runSearch(undefined, nextValue);
    }
  }

  function rememberSearch(value: string) {
    setRecentSearches((current) => {
      const next = [value, ...current.filter((item) => item.toLocaleLowerCase() !== value.toLocaleLowerCase())].slice(0, 6);
      localStorage.setItem(storageKeys.recentSearches, JSON.stringify(next));
      return next;
    });
  }

  function toggleFavoriteNpc(alias: string | null) {
    if (!alias) {
      return;
    }
    setFavoriteNpcs((current) => {
      const next = current.includes(alias) ? current.filter((item) => item !== alias) : [alias, ...current].slice(0, 24);
      localStorage.setItem(storageKeys.favoriteNpcs, JSON.stringify(next));
      return next;
    });
  }

  function toggleFavoriteObject(value: string) {
    const item = value.trim();
    if (!item) {
      return;
    }
    setFavoriteObjects((current) => {
      const next = current.includes(item) ? current.filter((entry) => entry !== item) : [item, ...current].slice(0, 24);
      localStorage.setItem(storageKeys.favoriteObjects, JSON.stringify(next));
      return next;
    });
  }

  async function toggleAlwaysOnTop(nextValue: boolean) {
    setAlwaysOnTop(nextValue);
    localStorage.setItem(storageKeys.alwaysOnTop, String(nextValue));
    await applyAlwaysOnTop(nextValue);
    await saveConfig({ game_path: gamePath, save_path: savePath, query, always_on_top: nextValue });
  }

  async function applyAlwaysOnTop(value: boolean) {
    if (!isTauri) {
      return;
    }
    try {
      await getCurrentWindow().setAlwaysOnTop(value);
    } catch (caught) {
      setError(String(caught));
    }
  }

  return (
    <main className="app-shell">
      <section className="workspace-band">
        <div className="title-block">
          <p className="eyebrow">Soulash 2 Companion</p>
          <h1>Known crafting candidates</h1>
        </div>
        <div className="status-strip" aria-live="polite">
          <StatusPill label="Mode" value={environment?.mode ?? (isTauri ? "tauri" : "browser-dev")} />
          <StatusPill label="Core" value={indexReport ? "indexed" : "pending"} />
          <StatusPill label="Save" value={indexReport ? "indexed" : "pending"} />
          <StatusPill
            label="Blockers"
            value={(activeRules?.blockers.length ?? 0) + (activeCrafter?.blockers.length ?? 0)}
          />
        </div>
      </section>

      <section className="control-grid">
        <form className="path-panel" onSubmit={(event) => event.preventDefault()}>
          <label>
            Installation
            <div className="path-row">
              <input value={gamePath} onChange={(event) => setGamePath(event.target.value)} placeholder="Choose the Soulash 2 installation folder..." />
              <button type="button" className="icon-button" onClick={() => void choosePath("game")} disabled={busy !== null} title="Choose installation">
                <FolderOpen />
              </button>
            </div>
          </label>
          <label>
            Save
            <div className="path-row">
              <input value={savePath} onChange={(event) => setSavePath(event.target.value)} placeholder="Choose a Soulash 2 save folder..." />
              <button type="button" className="icon-button" onClick={() => void choosePath("save")} disabled={busy !== null} title="Choose save">
                <FolderOpen />
              </button>
            </div>
          </label>
          {saveEntries.length > 0 ? (
            <label>
              Saves found {saveRoot ? `in ${saveRoot}` : ""}
              <select value={savePath} onChange={(event) => setSavePath(event.target.value)}>
                {saveEntries.map((entry) => (
                  <option value={entry.path} key={entry.path}>
                    {shortPathName(entry.path)} · {formatTimestamp(entry.modified_unix_seconds)}
                  </option>
                ))}
              </select>
            </label>
          ) : null}
          <div className="button-row">
            <button type="button" onClick={runIndex} disabled={busy !== null}>
              {busy === "index" ? <Loader2 className="spin" /> : <Database />}
              Index
            </button>
            <button type="button" className="secondary" onClick={() => void refreshSaveOnly()} disabled={busy !== null}>
              {busy === "sync" ? <Loader2 className="spin" /> : <RefreshCw />}
              Sync save
            </button>
            <button type="button" className="secondary" onClick={runDiagnostics} disabled={busy !== null}>
              {busy === "diagnostics" ? <Loader2 className="spin" /> : <RefreshCw />}
              Diagnostics
            </button>
            <button type="button" className="secondary" onClick={() => void listSaves()} disabled={busy !== null}>
              {busy === "saves" ? <Loader2 className="spin" /> : <FolderOpen />}
              Saves
            </button>
            <button type="button" className="secondary" onClick={() => void loadCatalog()} disabled={busy !== null}>
              {busy === "catalog" ? <Loader2 className="spin" /> : <FileSearch />}
              Catalog
            </button>
            <button type="button" className="ghost" onClick={clearStoredPaths} disabled={busy !== null}>
              <X />
              Paths
            </button>
          </div>
        </form>

        <form className="search-panel" onSubmit={runSearch}>
          <label>
            Item
            <div className="search-row">
              <input ref={searchInputRef} value={query} onChange={(event) => setQuery(event.target.value)} />
              <button
                type="button"
                className={`icon-button ${favoriteObjects.includes(query.trim()) ? "favorite-on" : ""}`}
                onClick={() => toggleFavoriteObject(query)}
                disabled={busy !== null || !query.trim()}
                aria-label="Toggle item favorite"
              >
                <Star />
              </button>
              <button type="submit" disabled={busy !== null} aria-label="Search item">
                {busy === "search" ? <Loader2 className="spin" /> : <Search />}
              </button>
            </div>
          </label>
          <div className="hint-line">
            <CheckCircle2 />
            <span>{includeRejected ? "Showing candidates and rejected results." : "Showing actionable candidates only."}</span>
          </div>
          <div className="hint-line subtle">
            <Search />
            <span>Ctrl+K focuses search · Ctrl+I reindexes.</span>
          </div>
          {recentSearches.length > 0 ? (
            <div className="recent-row" aria-label="Recent searches">
              {recentSearches.map((item) => (
                <button
                  type="button"
                  className="recent-chip"
                  key={item}
                  onClick={() => {
                    setQuery(item);
                    void runSearch(undefined, includeRejected);
                  }}
                >
                  {item}
                </button>
              ))}
            </div>
          ) : null}
          {favoriteObjects.length > 0 ? (
            <div className="favorite-object-row" aria-label="Favorite items">
              {favoriteObjects.map((item) => (
                <button
                  type="button"
                  className="favorite-object-chip"
                  key={item}
                  onClick={() => {
                    setQuery(item);
                    void runSearch(undefined, includeRejected);
                  }}
                >
                  <Star />
                  {item}
                </button>
              ))}
            </div>
          ) : null}
          <label className="toggle-line">
            <input
              type="checkbox"
              checked={includeRejected}
              onChange={(event) => toggleRejected(event.target.checked)}
              disabled={busy !== null}
            />
            Show rejected
          </label>
        </form>
      </section>

      {busy ? <ProgressBand busy={busy} step={busyStep} /> : null}

      {error ? <ErrorBanner message={error} /> : null}

      <section className="environment-strip">
        <span>Static DB: {environment?.static_database ?? "pending"}</span>
        <span>Save DB: {environment?.save_database ?? "pending"}</span>
        <span>Config: {environment?.config_path ?? "pending"}</span>
      </section>

      <section className="filter-panel">
        <div className="panel-title">
          <SlidersHorizontal />
          <h2>Filters</h2>
        </div>
        <label>
          NPC or zone
          <input value={npcFilter} onChange={(event) => setNpcFilter(event.target.value)} placeholder="Ilysia, weaponsmith, region..." />
        </label>
        <label>
          Skill
          <input value={skillFilter} onChange={(event) => setSkillFilter(event.target.value)} placeholder="weaponsmith" />
        </label>
        <label>
          Minimum NPC level
          <input value={minimumLevel} onChange={(event) => setMinimumLevel(event.target.value)} inputMode="numeric" placeholder="14" />
        </label>
        <label>
          Status
          <select value={statusFilter} onChange={(event) => setStatusFilter(event.target.value)}>
            <option value="all">All</option>
            <option value="candidate">Candidates</option>
            <option value="insufficient_skill_level">Insufficient level</option>
            <option value="missing_skill">Missing skill</option>
            <option value="missing_crafter_role">Not a crafter</option>
            <option value="missing_recipe_milestone">Does not know recipe</option>
            <option value="unknown_requirements">Unknown requirements</option>
          </select>
        </label>
        <label>
          Location
          <select value={locationFilter} onChange={(event) => setLocationFilter(event.target.value)}>
            <option value="all">All</option>
            <option value="current">With coordinates</option>
            <option value="knowledge">Knowledge/town</option>
            <option value="stale">Stale zone</option>
            <option value="missing">No position</option>
          </select>
        </label>
        <label className="toggle-line config-toggle">
          <input type="checkbox" checked={alwaysOnTop} onChange={(event) => void toggleAlwaysOnTop(event.target.checked)} />
          Always on top
        </label>
        {selectedZone ? (
          <button type="button" className="ghost" onClick={() => setSelectedZone(null)}>
            <X />
            Clear zone
          </button>
        ) : null}
      </section>

      {catalog ? (
        <section className="catalog-section">
          <div className="section-heading">
            <h2>Catalog disponible</h2>
            <span>{filteredCatalog.length}/{catalog.total_items} items</span>
          </div>
          <div className="catalog-controls">
            <label>
              Text
              <input value={catalogText} onChange={(event) => setCatalogText(event.target.value)} placeholder="sword, leather, potion..." />
            </label>
            <label>
              Category
              <select value={catalogCategory} onChange={(event) => setCatalogCategory(event.target.value)}>
                <option value="all">All</option>
                {catalog.categories.map((category) => (
                  <option value={category.category} key={category.category}>{category.category} ({category.item_count})</option>
                ))}
              </select>
            </label>
            <label>
              Skill
              <select value={catalogSkill} onChange={(event) => setCatalogSkill(event.target.value)}>
                <option value="all">All</option>
                {catalog.skills.map((skill) => (
                  <option value={skill.skill_id} key={skill.skill_id}>{humanizeSkill(skill.skill_id)} ({skill.item_count})</option>
                ))}
              </select>
            </label>
          </div>
          <div className="catalog-list">
            {filteredCatalog.map((item, index) => (
              <button
                type="button"
                className="catalog-item"
                key={`${item.item_id}-${item.skill_id ?? "none"}-${item.required_level ?? "none"}-${index}`}
                onClick={() => {
                  setQuery(item.item_name ?? item.item_id);
                  void runSearch(undefined, includeRejected);
                }}
              >
                <strong>{item.item_name ?? item.item_id}</strong>
                <span>{item.category}</span>
                <span>{item.skill_id ? humanizeSkill(item.skill_id) : "skill pending"}</span>
                <span>lvl {item.required_level ?? "-"}</span>
              </button>
            ))}
          </div>
        </section>
      ) : null}

      <section className="insight-grid">
        <MetricPanel
          icon={<Hammer />}
          title="Rules"
          rows={[
            ["Requirements", activeRules?.recipe_requirements],
            ["Recipes", activeRules?.recipes_with_requirements],
            ["NPC", activeRules?.known_npcs],
            ["NPC skills", activeRules?.npc_skill_rows],
          ]}
          blockers={activeRules?.blockers ?? []}
        />
        <MetricPanel
          icon={<FileSearch />}
          title="Crafter"
          rows={[
            ["Tokens", activeCrafter?.total_tokens],
            ["Distinct", activeCrafter?.distinct_tokens],
            ["Recipe ID", activeCrafter?.matching_recipe_tokens],
            ["Item ID", activeCrafter?.matching_item_tokens],
          ]}
          blockers={activeCrafter?.blockers ?? []}
        />
      </section>

      <section className="results-section">
        <div className="section-heading">
          <h2>Results</h2>
          <span>{searchReport ? `${filteredResults.length}/${searchReport.results.length} ${includeRejected ? "results" : "candidates"}` : "no search"}</span>
        </div>
        {searchReport ? (
          <div className="result-list">
            {searchReport.results.length === 0 ? (
              <div className="empty-state">
                <ShieldAlert />
                <span>No actionable candidates for this query.</span>
              </div>
            ) : (
              filteredResults.map((result, index) => {
                const key = resultKey(result, index);
                return (
                  <ResultRow
                    key={key}
                    result={result}
                    expanded={expanded[key] ?? false}
                    selected={key === selectedResultKey || (!selectedResultKey && index === 0)}
                    favorite={Boolean(result.npc_alias && favoriteNpcs.includes(result.npc_alias))}
                    onToggle={() => setExpanded((current) => ({ ...current, [key]: !current[key] }))}
                    onSelect={() => setSelectedResultKey(key)}
                    onFavorite={() => toggleFavoriteNpc(result.npc_alias)}
                  />
                );
              })
            )}
          </div>
        ) : (
          <div className="empty-state">
            <Search />
            <span>Index and search an item to see NPC candidates.</span>
          </div>
        )}
      </section>

      {selectedResult ? (
        <NpcPanel
          result={selectedResult}
          relatedResults={selectedNpcResults}
          favorite={Boolean(selectedResult.npc_alias && favoriteNpcs.includes(selectedResult.npc_alias))}
          onFavorite={() => toggleFavoriteNpc(selectedResult.npc_alias)}
        />
      ) : null}

      {zoneGroups.length > 0 ? (
        <section className="zone-section">
          <div className="section-heading">
            <h2>Zones</h2>
            <span>{zoneGroups.length} groups</span>
          </div>
          <div className="zone-grid">
            {zoneGroups.map((zone) => (
              <ZoneCard
                key={zone.label}
                zone={zone}
                selected={zone.label === selectedZone}
                onSelect={() => {
                  setSelectedZone(zone.label);
                  setSelectedResultKey(resultKey(zone.firstResult, zone.firstIndex));
                }}
              />
            ))}
          </div>
        </section>
      ) : null}

      {selectedZoneGroup ? <ZonePanel zone={selectedZoneGroup} onClear={() => setSelectedZone(null)} /> : null}

      <section className="config-panel">
        <div className="panel-title">
          <Settings />
          <h2>Settings</h2>
        </div>
        <DetailGroup
          title="Local storage"
          values={[
            `favorite NPCs: ${favoriteNpcs.length}`,
            `favorite items: ${favoriteObjects.length}`,
            `recent searches: ${recentSearches.length}`,
            `always on top: ${alwaysOnTop ? "yes" : "no"}`,
            `sync save: manual${lastSyncAt ? `, last ${lastSyncAt}` : ""}`,
          ]}
        />
        <DetailGroup
          title="Sync"
          values={[
            "manual by default to avoid reindexing every autosave",
            "the Sync save button reindexes only the save, not core/mods",
            "future watcher: notify/wait for idle before reindexing",
          ]}
        />
        <DetailGroup title="Windows pending" values={["validate DPI", "validate window persistence", "validate packaging", "open logs/config with native shell"]} warn />
      </section>
    </main>
  );
}

function ProgressBand({ busy, step }: { busy: string; step: string | null }) {
  const syncSteps: BusyStep[] = [
    { key: "snapshot", label: "Copying safe save snapshot" },
    { key: "save", label: "Reindexing save" },
    { key: "rules", label: "Updating results" },
    { key: "ready", label: "Ready" },
  ];
  const steps = busy === "index" ? indexSteps : busy === "sync" ? syncSteps : [{ key: busy, label: busyLabel(busy) }];
  const activeIndex = Math.max(
    0,
    steps.findIndex((item) => item.key === step),
  );
  return (
    <section className="progress-band" aria-live="polite">
      <div className="progress-head">
        <Loader2 className="spin" />
        <span>{busyLabel(busy)}</span>
      </div>
      <div className="progress-steps">
        {steps.map((item, index) => (
          <span className={index <= activeIndex ? "active" : ""} key={item.key}>
            {item.label}
          </span>
        ))}
      </div>
    </section>
  );
}

async function callBackend<T>(command: string, payload: Record<string, unknown> = {}): Promise<T> {
  if (window.__TAURI_INTERNALS__) {
    return invoke<T>(command, payload);
  }
  const response = await fetch(`/api/${command}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  const body = await response.json().catch(() => null);
  if (!response.ok) {
    throw new Error(body?.error ?? `HTTP ${response.status}`);
  }
  return body as T;
}

function StatusPill({ label, value }: { label: string; value: string | number }) {
  return (
    <div className="status-pill">
      <span>{label}</span>
      <strong>{value}</strong>
    </div>
  );
}

function ErrorBanner({ message }: { message: string }) {
  return (
    <section className="error-banner" role="alert">
      <AlertTriangle />
      <span>{message}</span>
    </section>
  );
}

function MetricPanel({
  icon,
  title,
  rows,
  blockers,
}: {
  icon: React.ReactNode;
  title: string;
  rows: Array<[string, number | undefined]>;
  blockers: string[];
}) {
  return (
    <article className="metric-panel">
      <div className="panel-title">
        {icon}
        <h2>{title}</h2>
      </div>
      <dl>
        {rows.map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{formatNumber(value)}</dd>
          </div>
        ))}
      </dl>
      <div className="blocker-row">
        {blockers.length === 0 ? <span className="ok-token">sin bloqueos</span> : blockers.map((blocker) => <span key={blocker}>{humanizeToken(blocker)}</span>)}
      </div>
    </article>
  );
}

function ResultRow({
  result,
  expanded,
  selected,
  favorite,
  onToggle,
  onSelect,
  onFavorite,
}: {
  result: CraftResult;
  expanded: boolean;
  selected: boolean;
  favorite: boolean;
  onToggle: () => void;
  onSelect: () => void;
  onFavorite: () => void;
}) {
  const locationQuality = resultLocationQuality(result);
  return (
    <article className={`result-row ${expanded ? "expanded" : ""} ${selected ? "selected" : ""}`}>
      <button className="row-toggle" type="button" onClick={onToggle} aria-label="Toggle details">
        {expanded ? <ChevronDown /> : <ChevronRight />}
      </button>
      <button className={`favorite-button ${favorite ? "active" : ""}`} type="button" onClick={onFavorite} aria-label="Toggle NPC favorite">
        <Star />
      </button>
      <button className="result-main result-select" type="button" onClick={onSelect}>
        <h3>{result.item_name ?? result.item_id}</h3>
        <p>{result.npc_display_name ?? result.npc_alias ?? "no NPC assigned"} · {humanizeStatus(result.status)}</p>
        <p>{locationSummary(result)}</p>
      </button>
      <div className="result-metrics">
        <span>{humanizeSkill(result.required_skill_id)}</span>
        <span>req {result.required_skill_level ?? "-"}</span>
        <span>npc {result.npc_skill_level ?? "-"}</span>
      </div>
      <div className="evidence-list">
        {result.evidence.includes("known_npc_candidate") ? <span className="ok-token">NPC known in your save</span> : null}
        <span>{humanizeStatus(result.status)}</span>
        <span className={locationQuality === "current" ? "ok-token" : "warn"}>{locationQualityLabel(locationQuality)}</span>
        {result.unmet_requirements.slice(0, 2).map((entry) => (
          <span className="warn" key={entry}>{humanizeToken(entry)}</span>
        ))}
      </div>
      {expanded ? (
        <div className="result-detail">
          <DetailGroup title="NPC" values={[result.npc_display_name ?? "name unavailable", result.npc_alias ?? "alias unavailable", result.npc_location?.label ?? "city/zone pending"]} />
          <DetailGroup title="Technical" values={[result.item_id, result.recipe_id, result.required_skill_id ?? "unknown skill"]} />
          <DetailGroup title="Evidence" values={result.evidence.map(humanizeToken)} />
          <DetailGroup title="Blockers" values={result.unmet_requirements.map(humanizeToken)} warn />
          <DetailGroup title="Location" values={locationDetails(result.npc_location)} />
          <DetailGroup title="How to read it" values={[locationHelp(result)]} warn={locationQuality !== "current"} />
        </div>
      ) : null}
    </article>
  );
}

function NpcPanel({
  result,
  relatedResults,
  favorite,
  onFavorite,
}: {
  result: CraftResult;
  relatedResults: CraftResult[];
  favorite: boolean;
  onFavorite: () => void;
}) {
  return (
    <section className="npc-panel">
      <div className="npc-heading">
        <div>
          <p className="eyebrow">NPC sheet</p>
          <h2>{result.npc_display_name ?? result.npc_alias ?? "Unnamed NPC"}</h2>
        </div>
        <button className={`favorite-wide ${favorite ? "active" : ""}`} type="button" onClick={onFavorite}>
          <Star />
          Favorite
        </button>
      </div>
      <div className="npc-summary-grid">
        <InfoTile icon={<MapPin />} label="Last recorded zone" value={result.npc_location?.label ?? "Not available"} />
        <InfoTile icon={<Hammer />} label="Skill" value={humanizeSkill(result.required_skill_id)} />
        <InfoTile icon={<Users />} label="NPC level / requirement" value={`${result.npc_skill_level ?? "-"} / ${result.required_skill_level ?? "-"}`} />
        <InfoTile icon={<ShieldAlert />} label="Status" value={humanizeStatus(result.status)} />
      </div>
      <div className="npc-detail-grid">
        <DetailGroup title="Item candidates in this search" values={relatedResults.map((item) => item.item_name ?? item.item_id)} />
        <DetailGroup title="Location" values={[locationQualityLabel(resultLocationQuality(result)), locationHelp(result)]} warn={resultLocationQuality(result) !== "current"} />
        <DetailGroup title="Evidence" values={result.evidence.map(humanizeToken)} />
        <DetailGroup title="Blockers" values={result.unmet_requirements.map(humanizeToken)} warn />
      </div>
    </section>
  );
}

function InfoTile({ icon, label, value }: { icon: React.ReactNode; label: string; value: string }) {
  return (
    <div className="info-tile">
      {icon}
      <span>{label}</span>
      <strong>{value}</strong>
    </div>
  );
}

type ZoneGroup = {
  label: string;
  npcCount: number;
  itemCount: number;
  bestSkillLevel: number | null;
  firstResult: CraftResult;
  firstIndex: number;
  npcs: string[];
  items: string[];
};

function ZoneCard({ zone, selected, onSelect }: { zone: ZoneGroup; selected: boolean; onSelect: () => void }) {
  return (
    <article className={`zone-card ${selected ? "selected" : ""}`}>
      <div className="zone-title">
        <MapPin />
        <h3>{zone.label}</h3>
      </div>
      <div className="zone-stats">
        <span>{zone.npcCount} NPC</span>
        <span>{zone.itemCount} objetos</span>
        <span>skill {zone.bestSkillLevel ?? "-"}</span>
      </div>
      <p>{zone.npcs.slice(0, 3).join(", ")}</p>
      <div className="button-row">
        <button type="button" className="secondary" onClick={onSelect}>View NPC</button>
      </div>
    </article>
  );
}

function ZonePanel({ zone, onClear }: { zone: ZoneGroup; onClear: () => void }) {
  return (
    <section className="zone-panel">
      <div className="npc-heading">
        <div>
          <p className="eyebrow">Selected zone</p>
          <h2>{zone.label}</h2>
        </div>
        <button type="button" className="ghost" onClick={onClear}>
          <X />
          Clear filter
        </button>
      </div>
      <div className="npc-summary-grid">
        <InfoTile icon={<Users />} label="NPC" value={String(zone.npcCount)} />
        <InfoTile icon={<Hammer />} label="Items" value={String(zone.itemCount)} />
        <InfoTile icon={<Star />} label="Best skill" value={String(zone.bestSkillLevel ?? "-")} />
        <InfoTile icon={<MapPin />} label="Sample" value={zone.npcs[0] ?? "No NPC"} />
      </div>
      <div className="npc-detail-grid">
        <DetailGroup title="NPC in zone" values={zone.npcs} />
        <DetailGroup title="Items in zone" values={zone.items} />
      </div>
    </section>
  );
}

function DetailGroup({ title, values, warn = false }: { title: string; values: string[]; warn?: boolean }) {
  return (
    <div className="detail-group">
      <strong>{title}</strong>
      <div className="evidence-list">
        {values.map((value, index) => (
          <span className={warn ? "warn" : ""} key={`${title}-${value}-${index}`}>{value}</span>
        ))}
      </div>
    </div>
  );
}

function busyLabel(value: string) {
  switch (value) {
    case "index":
      return "Indexing";
    case "diagnostics":
      return "Updating diagnostics";
    case "search":
      return "Searching candidates";
    case "sync":
      return "Syncing save";
    case "saves":
      return "Searching saves";
    case "catalog":
      return "Loading catalog";
    default:
      return "Working";
  }
}

function humanizeStatus(value: CraftStatus) {
  switch (value) {
    case "candidate_by_explicit_crafter_unconfirmed":
      return "Direct save crafter";
    case "candidate_by_skill_and_level_unconfirmed":
      return "Possible by skill and level";
    case "candidate_by_skill_unconfirmed":
      return "Possible by skill";
    case "insufficient_skill_level":
      return "Insufficient level";
    case "missing_skill":
      return "Missing skill";
    case "missing_crafter_role":
      return "Not a crafter";
    case "missing_recipe_milestone":
      return "Does not know this recipe";
    case "unknown_requirements":
      return "Unknown requirements";
    case "no_known_npc_data":
      return "No Known NPCs";
  }
}

function humanizeSkill(value: string | null) {
  if (!value) {
    return "unknown skill";
  }
  return value.replace(/^core_2_/, "").replace(/_/g, " ");
}

function humanizeToken(value: string) {
  const known: Record<string, string> = {
    static_recipe_candidate: "static recipe",
    known_npc_candidate: "Known NPC",
    skill_level_requirement_candidate: "skill and level",
    crafter_component_recipe_candidate: "token Crafter",
    craftability_rules_unconfirmed: "full rules pending",
    crafter_semantics_unconfirmed: "Crafter semantics pending",
    mod_priority_unconfirmed: "mod priority pending",
    mod_priority_unknown: "unknown mod priority",
    no_skill_requirement_confirmed: "required skill unconfirmed",
    skill_level_requirement_not_met: "insufficient skill level",
    region_file: "region file",
    region_id: "region ID",
    region_owner_candidate: "region owner",
    region_owner_name_candidate_unconfirmed: "owner name pending confirmation",
    region_file_exists_name_unresolved: "region exists, name pending",
    region_file_missing: "region file not found",
    stale_region_file: "region registrada",
    stale_region_id: "ID de region registrado",
    stale_position_coordinates: "stale position",
    knowledge_member_town: "Knowledge town",
    knowledge_member_town_candidate: "Knowledge location candidate",
  };
  return known[value] ?? value.replace(/_/g, " ");
}

function locationDetails(location: NpcLocationHint | null) {
  if (!location) {
    return ["Unparsed Position", "The save does not provide coordinates for this known NPC."];
  }
  return [
    location.label,
    `area ${location.area_id ?? "unknown"}`,
    `x ${location.x ?? "-"}, y ${location.y ?? "-"}`,
    humanizeToken(location.semantic_kind),
    humanizeToken(location.semantic_status),
    `raw ${location.raw_fields.join(" | ")}`,
  ];
}

type LocationQuality = "current" | "knowledge" | "stale" | "missing";

function resultLocationQuality(result: CraftResult): LocationQuality {
  const location = result.npc_location;
  if (!location) {
    return "missing";
  }
  if (location.semantic_kind === "knowledge_member_town") {
    return "knowledge";
  }
  if (
    location.semantic_status === "stale_position_coordinates"
    || location.x === -10_000_000
    || location.y === -10_000_000
  ) {
    return "stale";
  }
  if (location.x !== null && location.y !== null) {
    return "current";
  }
  return "missing";
}

function locationQualityLabel(quality: LocationQuality) {
  switch (quality) {
    case "current":
      return "with current coordinates";
    case "knowledge":
      return "Knowledge town";
    case "stale":
      return "stale zone";
    case "missing":
      return "no save position";
  }
}

function locationSummary(result: CraftResult) {
  const quality = resultLocationQuality(result);
  if (quality === "missing") {
    return "no save position";
  }
  return result.npc_location?.label ?? "no save position";
}

function locationHelp(result: CraftResult) {
  const quality = resultLocationQuality(result);
  if (quality === "current") {
    return "The save provides a parsed region and coordinates; this is the most useful location clue.";
  }
  if (quality === "knowledge") {
    return "The location comes from the NPC Knowledge/faction data; it is a better clue than stale Position data.";
  }
  if (quality === "stale") {
    return "The save remembers the region, but the coordinates are sentinel values; use it as a weak clue, not an exact destination.";
  }
  return "The NPC is known by the save, but this entity has no Position; it may be outside the loaded zone or not locatable with the current index.";
}

function formatNumber(value: number | undefined) {
  return value === undefined ? "-" : new Intl.NumberFormat("en").format(value);
}

function shortPathName(value: string) {
  const parts = value.split(/[\\/]/).filter(Boolean);
  return parts.length > 0 ? parts[parts.length - 1] : value;
}

function persistOptionalString(key: string, value: string | null | undefined) {
  if (value === null || value === undefined || value === "") {
    localStorage.removeItem(key);
    return;
  }
  localStorage.setItem(key, value);
}

function formatTimestamp(value: number | null) {
  if (!value) {
    return "unknown date";
  }
  return new Intl.DateTimeFormat("en", { dateStyle: "short", timeStyle: "short" }).format(value * 1000);
}

function resultKey(result: CraftResult, _index: number) {
  return `${result.item_id}-${result.recipe_id}-${result.npc_alias ?? "none"}-${result.status}`;
}

function buildZoneGroups(results: CraftResult[]): ZoneGroup[] {
  const groups = new Map<string, { firstResult: CraftResult; firstIndex: number; npcs: Map<string, string>; items: Set<string>; bestSkillLevel: number | null }>();
  results.forEach((result, index) => {
    const label = result.npc_location?.label ?? "Location no disponible";
    const current = groups.get(label) ?? {
      firstResult: result,
      firstIndex: index,
      npcs: new Map<string, string>(),
      items: new Set<string>(),
      bestSkillLevel: null,
    };
    current.npcs.set(result.npc_alias ?? `npc-${index}`, result.npc_display_name ?? result.npc_alias ?? "Unnamed NPC");
    current.items.add(result.item_name ?? result.item_id);
    if (result.npc_skill_level !== null) {
      current.bestSkillLevel = Math.max(current.bestSkillLevel ?? result.npc_skill_level, result.npc_skill_level);
    }
    groups.set(label, current);
  });
  return Array.from(groups.entries())
    .map(([label, group]) => ({
      label,
      npcCount: group.npcs.size,
      itemCount: group.items.size,
      bestSkillLevel: group.bestSkillLevel,
      firstResult: group.firstResult,
      firstIndex: group.firstIndex,
      npcs: Array.from(group.npcs.values()).sort((left, right) => left.localeCompare(right)),
      items: Array.from(group.items.values()).sort((left, right) => left.localeCompare(right)),
    }))
    .sort((left, right) => right.npcCount - left.npcCount || left.label.localeCompare(right.label));
}

function filterCatalog(items: CraftableCatalogItem[], text: string, category: string, skill: string) {
  const normalizedText = text.trim().toLocaleLowerCase();
  return items.filter((item) => {
    if (category !== "all" && item.category !== category) {
      return false;
    }
    if (skill !== "all" && item.skill_id !== skill) {
      return false;
    }
    if (normalizedText) {
      const haystack = [item.item_name, item.item_id, item.category, item.skill_id]
        .filter(Boolean)
        .join(" ")
        .toLocaleLowerCase();
      if (!haystack.includes(normalizedText)) {
        return false;
      }
    }
    return true;
  });
}

function filterResults(
  results: CraftResult[],
  filters: {
    npcFilter: string;
    skillFilter: string;
    minimumLevel: string;
    statusFilter: string;
    locationFilter: string;
    selectedZone: string | null;
  },
) {
  const npcFilter = filters.npcFilter.trim().toLocaleLowerCase();
  const skillFilter = filters.skillFilter.trim().toLocaleLowerCase();
  const minimumLevel = filters.minimumLevel.trim() ? Number(filters.minimumLevel) : null;
  return results.filter((result) => {
    if (filters.selectedZone && (result.npc_location?.label ?? "Location no disponible") !== filters.selectedZone) {
      return false;
    }
    if (npcFilter) {
      const haystack = [result.npc_display_name, result.npc_alias, result.npc_location?.label]
        .filter(Boolean)
        .join(" ")
        .toLocaleLowerCase();
      if (!haystack.includes(npcFilter)) {
        return false;
      }
    }
    if (skillFilter && !humanizeSkill(result.required_skill_id).toLocaleLowerCase().includes(skillFilter)) {
      return false;
    }
    if (minimumLevel !== null && Number.isFinite(minimumLevel) && (result.npc_skill_level ?? -1) < minimumLevel) {
      return false;
    }
    if (filters.statusFilter === "candidate" && !result.status.startsWith("candidate_")) {
      return false;
    }
    if (filters.statusFilter !== "all" && filters.statusFilter !== "candidate" && result.status !== filters.statusFilter) {
      return false;
    }
    if (filters.locationFilter !== "all" && resultLocationQuality(result) !== filters.locationFilter) {
      return false;
    }
    return true;
  }).sort(compareResultsForUsefulness);
}

function compareResultsForUsefulness(left: CraftResult, right: CraftResult) {
  return resultUsefulnessScore(left) - resultUsefulnessScore(right)
    || (right.npc_skill_level ?? -1) - (left.npc_skill_level ?? -1)
    || (left.npc_display_name ?? left.npc_alias ?? "").localeCompare(right.npc_display_name ?? right.npc_alias ?? "");
}

function resultUsefulnessScore(result: CraftResult) {
  const statusScore: Record<CraftStatus, number> = {
    candidate_by_explicit_crafter_unconfirmed: 0,
    candidate_by_skill_and_level_unconfirmed: 10,
    candidate_by_skill_unconfirmed: 20,
    insufficient_skill_level: 40,
    missing_skill: 50,
    missing_crafter_role: 55,
    missing_recipe_milestone: 56,
    unknown_requirements: 60,
    no_known_npc_data: 70,
  };
  const locationScore: Record<LocationQuality, number> = {
    current: 0,
    knowledge: 2,
    stale: 5,
    missing: 10,
  };
  return statusScore[result.status] + locationScore[resultLocationQuality(result)];
}

function readStringList(key: string) {
  try {
    const value = JSON.parse(localStorage.getItem(key) ?? "[]");
    return Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : [];
  } catch {
    return [];
  }
}
