import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { api, PREFS, type CloneSource, type Place, type Prefs, type PortRow, type Project, type Session, type Snapshot, type Start } from "./ipc/client";
import { ClaudeCorner, ClaudeView, lastSize } from "./features/Claude";
import { CloneHost } from "./features/Clone";
import { ConflictDialog, FreeDialog, ReviewDialog } from "./features/Dialogs";
import { DockerView } from "./features/Docker";
import { ForgesView } from "./features/Forges";
import { LinkHost } from "./features/Links";
import { JournalView } from "./features/Journal";
import { PackagesView } from "./features/Packages";
import { Palette } from "./features/Palette";
import { PortsView } from "./features/Ports";
import { ProjectsView } from "./features/Projects";
import { ServicesView } from "./features/Services";
import { SettingsView } from "./features/Settings";
import { Scene } from "./Scene";
import type { Sea } from "./sea";
import { UpdateDialog, useUpdate } from "./features/Update";
import { Icon } from "./ui";

export type View = "projects" | "claude" | "ports" | "services" | "docker" | "packages" | "forges" | "journal" | "settings";
export type Tab = "claude" | "output" | "commands" | "git" | "settings";
type Ask = { kind: "review" | "conflict"; project: Project } | { kind: "free"; row: PortRow } | null;

export interface Actions {
  /** Exécute une action, montre son erreur éventuelle et rafraîchit. Renvoie vrai si elle a réussi. */
  run: (f: () => Promise<unknown>) => Promise<boolean>;
  launch: (p: Project) => void;
  stop: (p: Project) => void;
  free: (r: PortRow) => void;
  add: () => void;
  clone: (s: CloneSource) => void;
  select: (id: string, tab?: Tab) => void;
  go: (v: View) => void;
  /** Ouvre Claude dans ce projet. */
  claude: (p: Project) => void;
}

export const VIEWS: [View, string][] = [["projects", "Projets"], ["claude", "Claude"], ["ports", "Ports"], ["services", "Services"], ["docker", "Docker"], ["packages", "Paquets"], ["forges", "Dépôts"], ["journal", "Journal"]];
export const TABS: [Tab, string][] = [["claude", "Claude"], ["output", "Sortie"], ["commands", "Commandes"], ["git", "Git"], ["settings", "Réglages"]];

export interface Look { veil: number; sea: Sea; size: number; usage: boolean; order: View[]; hidden: View[]; start: View | "last"; tab: Tab; reopen: "ask" | "auto" | "off" }
/** Réglages d'affichage. Le voile garde le texte lisible sur le port, d'où son minimum. */
export const LOOK: Look = { veil: 72, sea: matchMedia("(prefers-reduced-motion: reduce)").matches ? "fixe" : "anime", size: 14, usage: true, order: VIEWS.map((v) => v[0]), hidden: [], start: "projects", tab: "claude", reopen: "ask" };
const readLook = (): Look => {
  try {
    const old = JSON.parse(localStorage.getItem("apparence") ?? "{}");
    // Avant la houle, le voile valait 80 % par défaut : qui n'y a pas touché passe au nouveau.
    if (!old.sea && old.veil === 80) delete old.veil;
    const l: Look = { ...LOOK, ...old };
    // Une page ajoutée par une nouvelle version rejoint la liste au lieu de disparaître.
    const known = l.order.filter((v) => LOOK.order.includes(v));
    return { ...l, order: [...known, ...LOOK.order.filter((v) => !known.includes(v))], hidden: l.hidden.filter((v) => v !== "projects") };
  } catch { return LOOK; }
};
const firstView = (l: Look): View => {
  const v = l.start === "last" ? localStorage.getItem("derniere-page") as View | null : l.start;
  return v && LOOK.order.includes(v) && !l.hidden.includes(v) ? v : "projects";
};

export function App() {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [look, setLook] = useState<Look>(readLook);
  const [view, setView] = useState<View>(() => firstView(look));
  const [selected, setSelected] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>(look.tab);
  const [error, setError] = useState<string | null>(null);
  const [ask, setAsk] = useState<Ask>(null);
  const [palette, setPalette] = useState(false);
  const [prefs, setPrefs] = useState<Prefs>(PREFS);
  const [list, setList] = useState(true);
  const [claudeDir, setClaudeDir] = useState("");
  const [term, setTerm] = useState<number | null>(null);
  const [cloning, setCloning] = useState<CloneSource | null>(null);
  const [left, setLost] = useState<Session[]>([]);
  const { found: release, check } = useUpdate();
  const [updating, setUpdating] = useState(false);
  const turn = useRef(0);

  // Une session déjà rouverte, par n'importe quel chemin, n'est plus à proposer.
  const lost = left.filter((s) => !snap?.terminals.some((t) => t.session === s.id));
  const shown = look.order.filter((v) => !look.hidden.includes(v));

  const refresh = useCallback(async () => {
    const mine = ++turn.current;
    try {
      const s = await api.snapshot();
      // Une réponse plus ancienne n'écrase jamais une plus récente.
      if (mine === turn.current) setSnap(s);
      if (s.show != null) { setTerm(s.show); setView("claude"); }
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

  useEffect(() => { if (view !== "settings") localStorage.setItem("derniere-page", view); }, [view]);
  // L'ancien Claude peut mettre du temps à se fermer : tant qu'il vit, sa session n'est pas proposée. On regarde donc plusieurs fois.
  const settled = useRef(look.reopen === "off");
  useEffect(() => {
    if (settled.current) { api.forgetLost().catch(() => {}); return; }
    const end = Date.now() + 120000;
    const ask = async () => {
      if (!settled.current) {
        const l = await api.lostSessions().catch(() => null);
        // Tant que la proposition est affichée, on continue : la session a pu être rouverte ailleurs.
        if (l && !settled.current) { setLost(l); if (l.length || Date.now() < end) return; }
        else if (!settled.current && Date.now() < end) return;
      }
      clearInterval(t);
    };
    const t = setInterval(ask, 2000);
    ask();
    return () => clearInterval(t);
  }, []);

  useEffect(() => {
    document.documentElement.style.setProperty("--voile", `${look.veil}%`);
    localStorage.setItem("apparence", JSON.stringify(look));
  }, [look]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey) return;
      if (e.key.toLowerCase() === "k") { e.preventDefault(); if (!document.querySelector("dialog.modal[open]:not(.palette)")) setPalette((x) => !x); }
      const v = shown[Number(e.key) - 1];
      if (v) { e.preventDefault(); setView(v); }
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, [look]);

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

  // Sans onglet demandé, on garde celui qui est ouvert.
  const select = (id: string, t?: Tab) => { setView("projects"); setSelected(id); if (t) setTab(t); };
  const startNow = (p: Project) => { select(p.id, "output"); run(() => api.start(p.id)); };
  const afterReview = (p: Project) => (p.conflict ? setAsk({ kind: "conflict", project: p }) : startNow(p));

  const actions: Actions = {
    run, select,
    clone: setCloning,
    go: setView,
    claude: (p) => select(p.id, "claude"),
    launch: (p) => (p.trusted ? afterReview(p) : setAsk({ kind: "review", project: p })),
    stop: (p) => { run(() => api.stop(p.id)); },
    // Arrêter son propre projet est sans surprise ; Windows demande déjà confirmation pour un service.
    free: (r) => (r.owner.kind === "project" ? run(() => api.freePort(r)) : setAsk({ kind: "free", row: r })),
    add: () => { run(async () => { const id = await api.addProject(); if (id) select(id, "settings"); }); },
  };

  const startClaude = async (s: Start, p: Place) => {
    let id: number | null = null;
    await run(async () => { id = await api.startClaude(s, p, lastSize.cols, lastSize.rows); });
    if (id != null) { await refresh(); setTerm(id); }
    return id != null;
  };
  const resume = (s: Session) => {
    setView("claude");
    const here = snap?.terminals.find((t) => t.session === s.id && !t.over);
    if (here) setTerm(here.id);
    else startClaude({ kind: "resume", session: s.id }, { kind: "own" });
  };
  const reopen = async () => {
    const all = lost;
    settled.current = true;
    setLost([]);
    for (const s of all) await startClaude({ kind: "resume", session: s.id }, { kind: "own" });
    setView("claude");
  };
  const ready = snap != null;
  // Au tout premier instant, le cœur n'est pas encore prêt et refuserait : on attend sa première réponse.
  useEffect(() => { if (ready) api.prefs().then(setPrefs, (e) => setError(String(e))); }, [ready]);
  // Un court délai laisse à toutes les sessions perdues le temps d'apparaître.
  useEffect(() => {
    if (look.reopen !== "auto" || !ready || !lost.length || settled.current) return;
    const t = setTimeout(reopen, 2500);
    return () => clearTimeout(t);
  }, [lost.length, ready]);
  // Après un rechargement, on retrouve les sessions restées ouvertes.
  const shownTerm = snap?.terminals.some((t) => t.id === term) ? term : snap?.terminals[0]?.id ?? null;
  const waiting = snap?.terminals.filter((t) => t.news && !t.over).length ?? 0;
  const talking = snap?.terminals.filter((t) => !t.over).length ?? 0;

  const active = snap?.projects.filter((p) => p.phase.kind === "running" || p.phase.kind === "starting").length ?? 0;
  const counts: Record<View, number | null> = {
    projects: active || null,
    claude: talking || null,
    ports: snap?.ports.filter((r) => r.owner.kind !== "system").length || null,
    services: snap?.services.filter((s) => s.state === "running").length || null,
    docker: snap?.docker.containers.filter((c) => c.running).length || null,
    packages: null, forges: null, journal: null, settings: null,
  };

  const desk = { term: shownTerm, setTerm, start: startClaude, size: look.size, list, setList };
  const find = <button className="find-all" onClick={() => setPalette(true)}><span>Chercher ou agir</span><kbd>Ctrl K</kbd></button>;
  const page = (v: ReactNode) => <section className="pan one"><header>{find}</header>{v}</section>;

  return (
    <div className="app">
      <Scene sea={look.sea} />
      <nav className="quay" aria-label="Sections">
        {shown.map((id, i) => [id, VIEWS.find((v) => v[0] === id)![1], i] as const).map(([id, label, i]) => (
          <button key={id} className="nav" aria-current={view === id ? "page" : undefined} title={`${label}, Ctrl+${i + 1}`} onClick={() => setView(id)}>
            <Icon name={id} /><span>{label}</span>
            {counts[id] != null && <b className="count" data-news={(id === "claude" && waiting > 0) || undefined} title={id === "ports" ? "Hors ports de Windows" : id === "claude" && waiting ? "Une session a fini ou t'attend" : "En marche"}>{counts[id]}</b>}
          </button>
        ))}
        <div className="quay-end">
          {release && <button className="nav update" onClick={() => setUpdating(true)}>Version {release.version} disponible</button>}
          {look.usage && <ClaudeCorner usage={snap?.usage ?? null} onOpen={() => setView("claude")} />}
          <button className="nav" aria-current={view === "settings" ? "page" : undefined} onClick={() => setView("settings")}><Icon name="settings" /><span>Paramètres</span></button>
        </div>
      </nav>

      <main>
        <div role="alert">
          {error && <div className="error"><span>{error}</span><button className="quiet" onClick={() => setError(null)}>Fermer</button></div>}
          {lost.length > 0 && (
            <div className="lost"><span>{lost.length > 1 ? `${lost.length} sessions Claude étaient ouvertes` : `La session « ${lost[0].title} » était ouverte`} quand Portique s'est arrêté.</span>
              <button className="btn go" onClick={reopen}>{lost.length > 1 ? "Les rouvrir" : "La rouvrir"}</button><button className="quiet" onClick={() => { settled.current = true; setLost([]); api.forgetLost(); }}>Non merci</button></div>
          )}
        </div>
        {!snap ? <section className="pan"><p className="loading">Lecture de la machine…</p></section>
          : view === "projects" ? <ProjectsView snap={snap} selected={selected} tab={tab} setTab={setTab} desk={desk} find={find} actions={actions} />
          : view === "claude" ? <ClaudeView snap={snap} dir={claudeDir} setDir={setClaudeDir} desk={desk} actions={actions} />
          : page(view === "ports" ? <PortsView rows={snap.ports} actions={actions} />
            : view === "services" ? <ServicesView services={snap.services} ports={snap.ports} actions={actions} />
            : view === "docker" ? <DockerView docker={snap.docker} actions={actions} />
            : view === "packages" ? <PackagesView level={prefs.packages} projects={snap.projects} actions={actions} />
            : view === "forges" ? <ForgesView actions={actions} />
            : view === "settings" ? <SettingsView look={look} setLook={setLook} prefs={prefs} setPrefs={async (p) => { const old = prefs; setPrefs(p); try { await api.setPrefs(p); } catch (e) { setPrefs(old); throw e; } }} check={async () => { const r = await check(); if (r) setUpdating(true); return r; }} />
            : <JournalView />)}
      </main>

      <LinkHost run={run} />
      <CloneHost level={prefs.clone} view={snap?.clone ?? null} ask={cloning} setAsk={setCloning} actions={actions} />
      {updating && release && <UpdateDialog release={release} onClose={() => setUpdating(false)} busy={[...(snap?.projects ?? []).filter((p) => p.phase.kind === "running" || p.tasks.some((t) => t.phase.kind === "running")).map((p) => p.name), ...(talking ? [talking > 1 ? `${talking} sessions Claude, à rouvrir ensuite` : "ta session Claude, à rouvrir ensuite"] : [])]} />}
      {palette && snap && <Palette snap={snap} actions={actions} resume={resume} onClose={() => setPalette(false)} />}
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
