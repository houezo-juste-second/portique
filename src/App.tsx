import { useCallback, useEffect, useRef, useState } from "react";
import { api, type PortRow, type Project, type Snapshot } from "./ipc/client";
import { ConflictDialog, FreeDialog, ReviewDialog } from "./features/Dialogs";
import { DockerView } from "./features/Docker";
import { ForgesView } from "./features/Forges";
import { JournalView } from "./features/Journal";
import { PackagesView } from "./features/Packages";
import { Palette } from "./features/Palette";
import { PortsView } from "./features/Ports";
import { ProjectsView } from "./features/Projects";
import { ServicesView } from "./features/Services";

export type View = "projects" | "ports" | "services" | "docker" | "packages" | "forges" | "journal";
export type Tab = "output" | "settings";
type Ask = { kind: "review" | "conflict"; project: Project } | { kind: "free"; row: PortRow } | null;

export interface Actions {
  /** Exécute une action, montre son erreur éventuelle et rafraîchit. Renvoie vrai si elle a réussi. */
  run: (f: () => Promise<unknown>) => Promise<boolean>;
  launch: (p: Project) => void;
  stop: (p: Project) => void;
  free: (r: PortRow) => void;
  add: () => void;
  select: (id: string, tab?: Tab) => void;
  go: (v: View) => void;
}

const VIEWS: [View, string][] = [["projects", "Projets"], ["ports", "Ports"], ["services", "Services"], ["docker", "Docker"], ["packages", "Paquets"], ["forges", "Dépôts"], ["journal", "Journal"]];
const THEMES = { auto: "Thème du système", light: "Thème clair", dark: "Thème sombre" } as const;
type Theme = keyof typeof THEMES;

export function App() {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [view, setView] = useState<View>("projects");
  const [selected, setSelected] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>("output");
  const [error, setError] = useState<string | null>(null);
  const [ask, setAsk] = useState<Ask>(null);
  const [palette, setPalette] = useState(false);
  const [theme, setTheme] = useState<Theme>(() => (localStorage.getItem("theme") as Theme) || "auto");
  const turn = useRef(0);

  const refresh = useCallback(async () => {
    const mine = ++turn.current;
    try {
      const s = await api.snapshot();
      // Une réponse plus ancienne n'écrase jamais une plus récente.
      if (mine === turn.current) setSnap(s);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  useEffect(() => {
    let live = true;
    let timer = 0;
    const loop = async () => {
      if (!document.hidden) await refresh();
      if (live) timer = window.setTimeout(loop, 1500);
    };
    loop();
    return () => { live = false; clearTimeout(timer); };
  }, [refresh]);

  useEffect(() => {
    if (theme === "auto") delete document.documentElement.dataset.theme;
    else document.documentElement.dataset.theme = theme;
    localStorage.setItem("theme", theme);
  }, [theme]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey) return;
      if (e.key.toLowerCase() === "k") { e.preventDefault(); if (!document.querySelector("dialog.modal[open]:not(.palette)")) setPalette((x) => !x); }
      const v = VIEWS[Number(e.key) - 1];
      if (v) { e.preventDefault(); setView(v[0]); }
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, []);

  const run = useCallback(async (f: () => Promise<unknown>) => {
    setError(null);
    try {
      await f();
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    } finally {
      refresh();
    }
  }, [refresh]);

  const select = (id: string, t: Tab = "output") => { setView("projects"); setSelected(id); setTab(t); };
  const startNow = (p: Project) => { select(p.id); run(() => api.start(p.id)); };
  const afterReview = (p: Project) => (p.conflict ? setAsk({ kind: "conflict", project: p }) : startNow(p));

  const actions: Actions = {
    run, select,
    go: setView,
    launch: (p) => (p.trusted ? afterReview(p) : setAsk({ kind: "review", project: p })),
    stop: (p) => { run(() => api.stop(p.id)); },
    // Arrêter son propre projet est sans surprise ; Windows demande déjà confirmation pour un service.
    free: (r) => (r.owner.kind === "project" ? run(() => api.freePort(r)) : setAsk({ kind: "free", row: r })),
    add: () => { run(async () => { const id = await api.addProject(); if (id) select(id, "settings"); }); },
  };

  const active = snap?.projects.filter((p) => p.phase.kind === "running" || p.phase.kind === "starting").length ?? 0;
  const counts: Record<View, number | null> = {
    projects: active || null,
    ports: snap?.ports.filter((r) => r.owner.kind !== "system").length || null,
    services: snap?.services.filter((s) => s.state === "running").length || null,
    docker: snap?.docker.containers.filter((c) => c.running).length || null,
    packages: null, forges: null, journal: null,
  };

  return (
    <div className="app">
      <nav className="side" aria-label="Sections">
        <div className="brand">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 21V4h16v17M4 9h16M12 9v3" /><rect x="8.5" y="12.5" width="7" height="5" /></svg>
          <span>Portique</span>
        </div>
        {VIEWS.map(([id, label], i) => (
          <button key={id} className="nav" aria-current={view === id ? "page" : undefined} title={`Ctrl+${i + 1}`} onClick={() => setView(id)}>
            <span>{label}</span>
            {counts[id] != null && <span className="count" title={id === "ports" ? "Hors ports de Windows" : "En marche"}>{counts[id]}</span>}
          </button>
        ))}
        <div className="side-end">
          {active > 0 && <p>Fermer la fenêtre laisse tes projets tourner, près de l'horloge.</p>}
          <button className="quiet" onClick={() => setTheme(theme === "auto" ? "light" : theme === "light" ? "dark" : "auto")}>{THEMES[theme]}</button>
        </div>
      </nav>

      <div className="stage">
        <header className="top">
          <button className="search" onClick={() => setPalette(true)}>
            <span>Lancer, arrêter, libérer un port</span><kbd>Ctrl K</kbd>
          </button>
          <button className="btn" onClick={actions.add}>Ajouter un projet</button>
        </header>
        <div role="alert">
          {error && <div className="error"><span>{error}</span><button className="quiet" onClick={() => setError(null)}>Fermer</button></div>}
        </div>
        <main>
          {!snap ? <p className="loading">Lecture de la machine…</p>
            : view === "projects" ? <ProjectsView snap={snap} selected={selected} tab={tab} setTab={setTab} actions={actions} />
            : view === "ports" ? <PortsView rows={snap.ports} actions={actions} />
            : view === "services" ? <ServicesView services={snap.services} ports={snap.ports} actions={actions} />
            : view === "docker" ? <DockerView docker={snap.docker} actions={actions} />
            : view === "packages" ? <PackagesView projects={snap.projects} actions={actions} />
            : view === "forges" ? <ForgesView actions={actions} />
            : <JournalView />}
        </main>
      </div>

      {palette && snap && <Palette snap={snap} actions={actions} onClose={() => setPalette(false)} />}
      {ask?.kind === "review" && <ReviewDialog project={ask.project} onClose={() => setAsk(null)} onApproved={() => { setAsk(null); afterReview(ask.project); }} />}
      {ask?.kind === "conflict" && snap && (
        <ConflictDialog project={ask.project} row={snap.ports.find((r) => r.port === ask.project.expectedPort)} onClose={() => setAsk(null)}
          onSettings={() => { setAsk(null); select(ask.project.id, "settings"); }}
          onFree={async (r) => { setAsk(null); if (await run(() => api.freePort(r))) startNow(ask.project); }}
          onRetry={() => { setAsk(null); startNow(ask.project); }} />
      )}
      {ask?.kind === "free" && <FreeDialog row={ask.row} onClose={() => setAsk(null)} onFree={() => { setAsk(null); run(() => api.freePort(ask.row)); }} />}
    </div>
  );
}
