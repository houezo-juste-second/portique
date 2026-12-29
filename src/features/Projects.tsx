import { useEffect, useState, type CSSProperties, type ReactNode } from "react";
import type { Actions, Tab } from "../App";
import { api, type Project, type Settings, type Snapshot } from "../ipc/client";
import { More, Split, Splitter, useSize } from "../Layout";
import { Empty, Icon, Output } from "../ui";
import { ProjectClaude, type Desk } from "./Claude";
import { linkMenu, openLink, OpenButton } from "./Links";
import { Commands, GitPane, gitText } from "./Work";

const STATE: Record<string, string> = { running: "en marche", stopped: "arrêté", starting: "démarre", stopping: "s'arrête", missing: "introuvable", failed: "en erreur", blocked: "port occupé" };

function Rail({ p }: { p: Project }) {
  const stops = p.links.map((l) => ({ key: l.kind + l.name, label: l.name, state: l.state }));
  if (p.script) stops.push({ key: "script", label: p.script, state: p.phase.kind });
  return (
    <ol className="rail" aria-label="Chaîne de démarrage">
      {stops.map((s) => (
        <li key={s.key} data-state={s.state} title={`${s.label} : ${STATE[s.state]}`}>
          <i className="dot" data-state={s.state} aria-hidden="true" /><span>{s.label}</span><span className="sr">, {STATE[s.state]}</span>
        </li>
      ))}
    </ol>
  );
}

function since(t: number | null) {
  if (!t) return "";
  const m = Math.floor((Date.now() - t) / 60000);
  return m < 1 ? "à l'instant" : m < 60 ? `depuis ${m} min` : `depuis ${Math.floor(m / 60)} h ${String(m % 60).padStart(2, "0")}`;
}

function status(p: Project): string {
  if (!p.detected.exists) return "Dossier introuvable";
  switch (p.phase.kind) {
    case "starting": return p.phase.step;
    case "running": return `En marche ${since(p.since)}`;
    case "stopping": return "Arrêt en cours";
    case "failed": return p.phase.message;
    case "stopped": return p.conflict ? `Port ${p.expectedPort} déjà pris` : p.trusted ? "Prêt à lancer" : "Commandes à approuver";
  }
}

function Row({ p, open, actions }: { p: Project; open: boolean; actions: Actions }) {
  const k = p.phase.kind;
  const up = k === "running" || k === "starting";
  const port = p.livePorts[0] ?? p.expectedPort;
  return (
    <li className="project" data-open={open || undefined} data-state={k} onClick={() => actions.select(p.id)}>
      <div className="head">
        <button className="name" aria-pressed={open} title={p.dir} onClick={(e) => { e.stopPropagation(); actions.select(p.id); }}>{p.name}</button>
        {port != null && (p.livePorts.length
          ? <button className="port" data-live title={`Ouvrir http://localhost:${port}`} onClick={(e) => { e.stopPropagation(); openLink(`http://localhost:${port}`, p.id); }}>{port}<Icon name="open" /></button>
          : <span className={`port ${p.conflict ? "bad" : ""}`} title={p.conflict ? "Port occupé" : "Port prévu"}>{port}</span>)}
      </div>
      <div className="head">
        <p className={k === "failed" || p.conflict || !p.detected.exists ? "bad" : ""}>{status(p)}</p>
        <span onClick={(e) => e.stopPropagation()}>
          {up || k === "stopping"
            ? <button className="btn" disabled={k === "stopping"} onClick={() => actions.stop(p)}>Arrêter</button>
            : <button className={`btn ${p.conflict ? "stop" : "go"}`} disabled={!p.detected.exists} onClick={() => actions.launch(p)}>{p.conflict ? "Résoudre" : "Lancer"}</button>}
        </span>
      </div>
      <Rail p={p} />
      {gitText(p.git) && <button className="gitline" onClick={(e) => { e.stopPropagation(); actions.select(p.id, "git"); }}><Icon name="forges" />{gitText(p.git)}</button>}
    </li>
  );
}

/** Sortie du projet, ou d'une de ses commandes. */
export function ProjectOutput({ p, script }: { p: Project; script?: string }) {
  const key = script == null ? p.id : `${p.id}:${script}`;
  const [lines, setLines] = useState<string[]>([]);
  useEffect(() => {
    let live = true;
    let timer = 0;
    let run = 0;
    let next = 0;
    setLines([]);
    const loop = async () => {
      try {
        const c = await api.logs(key, run, next);
        if (!live) return;
        const fresh = c.run !== run;
        run = c.run;
        next = c.next;
        if (fresh || c.lines.length) setLines((old) => (fresh ? c.lines : [...old, ...c.lines]).slice(-3000));
      } catch { /* le prochain tour réessaie */ }
      if (live) timer = window.setTimeout(loop, 400);
    };
    loop();
    return () => { live = false; clearTimeout(timer); };
  }, [key]);
  return <Output lines={lines} empty={script == null ? `Lance ${p.name} pour voir sa sortie ici.` : "Rien d'affiché pour l'instant."} links={{ open: (u) => openLink(u, p.id), menu: (u, x, y) => linkMenu(u, x, y, p.id) }} />;
}

/** La sortie du projet sous Claude. Repliée tant que le projet n'a rien à montrer, sauf si l'utilisateur en décide autrement. */
function Docked({ p, children }: { p: Project; children: ReactNode }) {
  const [height, setHeight] = useSize("hauteur-sortie");
  const [choice, setChoice] = useState(() => localStorage.getItem("sortie-sous-claude"));
  const open = choice ? choice === "1" : p.phase.kind !== "stopped";
  const toggle = () => { const v = open ? "0" : "1"; localStorage.setItem("sortie-sous-claude", v); setChoice(v); };
  return (
    <div className="docked" data-open={open || undefined} style={height ? { "--sortie": `${height}px` } as CSSProperties : undefined}>
      {children}
      {open && <Splitter label="Hauteur de la sortie" axis="y" side="after" min={90} keep={200} onSize={setHeight} />}
      <section className="dock" aria-label={`Sortie de ${p.name}`}>
        <button className="quiet" aria-expanded={open} onClick={toggle}><Icon name="down" />Sortie du projet</button>
        {open && <ProjectOutput p={p} />}
      </section>
    </div>
  );
}

function Check({ label, hint, checked, onChange }: { label: string; hint?: string; checked: boolean; onChange: (v: boolean) => void }) {
  return <label className="check"><input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} /><span>{label}{hint && <small>{hint}</small>}</span></label>;
}

function SettingsForm({ p, snap, actions }: { p: Project; snap: Snapshot; actions: Actions }) {
  const [s, setS] = useState<Settings>({ name: p.name, script: p.script, port: p.port, services: p.services, containers: p.containers, compose: p.compose, openBrowser: p.openBrowser });
  const [saved, setSaved] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const set = (x: Partial<Settings>) => { setSaved(false); setS({ ...s, ...x }); };
  const toggle = (list: string[], v: string, on: boolean) => (on ? [...list, v] : list.filter((x) => x !== v));
  const services = [...new Set([...snap.services.filter((x) => x.name !== "com.docker.service").map((x) => x.name), ...p.services])];
  const containers = [...new Set([...snap.docker.containers.filter((c) => !c.composeDir).map((c) => c.name), ...p.containers])];
  const scripts = Object.entries(p.detected.scripts);
  return (
    <form className="settings" onSubmit={async (e) => { e.preventDefault(); setSaved(await actions.run(() => api.updateProject(p.id, s))); }}>
      <fieldset>
        <legend>Lancement</legend>
        <label>Nom<input value={s.name} maxLength={60} required onChange={(e) => set({ name: e.target.value })} /></label>
        <label>Script
          <select value={s.script ?? ""} onChange={(e) => set({ script: e.target.value || null })}>
            {p.detected.composeFile && <option value="">Aucun, Docker Compose seulement</option>}
            {scripts.map(([k, v]) => <option key={k} value={k}>{k} ({v.slice(0, 60)})</option>)}
          </select>
        </label>
        <label>Port
          <input type="number" min={1} max={65535} value={s.port ?? ""} placeholder={p.expectedPort ? `${p.expectedPort}, détecté` : "Détecté au lancement"}
            onChange={(e) => set({ port: e.target.value ? Number(e.target.value) : null })} />
          <small>Transmis au projet par la variable PORT. Certains outils, comme Vite, l'ignorent.</small>
        </label>
        <Check label="Ouvrir le navigateur quand le projet répond" checked={s.openBrowser} onChange={(v) => set({ openBrowser: v })} />
      </fieldset>
      <fieldset>
        <legend>À démarrer avant</legend>
        {p.detected.composeFile && <Check label="Docker Compose" hint={p.detected.composeFile} checked={s.compose} onChange={(v) => set({ compose: v })} />}
        {services.map((n) => <Check key={n} label={snap.services.find((x) => x.name === n)?.label ?? n} hint="Service Windows" checked={s.services.includes(n)} onChange={(v) => set({ services: toggle(s.services, n, v) })} />)}
        {containers.map((n) => <Check key={n} label={n} hint="Conteneur" checked={s.containers.includes(n)} onChange={(v) => set({ containers: toggle(s.containers, n, v) })} />)}
        {!p.detected.composeFile && !services.length && !containers.length && <p>Aucun service ni conteneur trouvé sur cette machine.</p>}
      </fieldset>
      <footer>
        <button className="btn go">Enregistrer</button>
        <span role="status">{saved && "Enregistré"}</span>
        {leaving
          ? <span className="leave">Ses fichiers restent en place. <button type="button" className="btn stop" onClick={() => actions.run(() => api.removeProject(p.id))}>Retirer</button> <button type="button" className="btn" onClick={() => setLeaving(false)}>Garder</button></span>
          : <button type="button" className="quiet leave" onClick={() => setLeaving(true)}>Retirer de Portique</button>}
      </footer>
    </form>
  );
}

const TABS: [Tab, string][] = [["claude", "Claude"], ["output", "Sortie"], ["commands", "Commandes"], ["git", "Git"], ["settings", "Réglages"]];

export function ProjectsView({ snap, selected, tab, setTab, desk, find, actions }: { snap: Snapshot; selected: string | null; tab: Tab; setTab: (t: Tab) => void; desk: Desk; find: ReactNode; actions: Actions }) {
  if (!snap.projects.length) {
    return (
      <section className="pan">
        <Empty title="Ajoute ton premier projet">
          <p>Choisis un dossier qui contient un package.json ou un fichier Docker Compose. Portique repère son script, son port et la base dont il a besoin, puis lance le tout d'un clic.</p>
          <div className="row"><button className="btn go" onClick={actions.add}>Choisir un dossier</button><button className="btn" onClick={() => actions.clone({ kind: "link", url: "" })}>Cloner un dépôt</button></div>
        </Empty>
      </section>
    );
  }
  const p = snap.projects.find((x) => x.id === selected) ?? snap.projects.find((x) => x.phase.kind === "running") ?? snap.projects[0];
  return (
    <Split list={desk.list && (
        <section className="pan side" aria-label="Projets">
          <header>{find}</header>
          <ul className="cards">{snap.projects.map((x) => <Row key={x.id} p={x} open={x.id === p.id} actions={actions} />)}</ul>
          <div className="pair"><button className="btn go" onClick={actions.add}>Ajouter un projet</button><button className="btn" onClick={() => actions.clone({ kind: "link", url: "" })}>Cloner</button></div>
        </section>
      )}>
      <section className="pan panel" aria-label={p.name}>
        <header>
          <button className="quiet" aria-expanded={desk.list} onClick={() => desk.setList(!desk.list)}>{desk.list ? "Masquer la liste" : "Projets"}</button>
          <h2>{p.name}</h2>
          <div className="tabs">{TABS.map(([id, label]) => <button key={id} aria-pressed={tab === id} onClick={() => setTab(id)}>{label}</button>)}</div>
          <div className="tools">
            {p.livePorts[0] != null && <OpenButton main url={`http://localhost:${p.livePorts[0]}`} project={p.id} />}
            <More label="Ouvrir le projet avec" items={[
              ...snap.editors.map((e) => ({ label: e === "code" ? "Ouvrir dans VS Code" : "Ouvrir dans Antigravity", go: () => { actions.run(() => api.openFolder(p.id, e)); } })),
              { label: "Ouvrir le dossier", hint: p.dir, go: () => { actions.run(() => api.openFolder(p.id, "folder")); } },
            ]} />
          </div>
        </header>
        {tab === "claude" ? <Docked key={p.id} p={p}><ProjectClaude p={p} snap={snap} desk={desk} actions={actions} /></Docked>
          : tab === "output" ? <ProjectOutput key={p.id} p={p} />
          : tab === "commands" ? <Commands key={p.id} p={p} actions={actions} />
          : tab === "git" ? <GitPane key={p.id} p={p} actions={actions} /> : <SettingsForm key={p.id} p={p} snap={snap} actions={actions} />}
      </section>
    </Split>
  );
}
