import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import type { Actions } from "../App";
import { api, type ClaudeAccount, type Place, type Project, type Session, type Snapshot, type Start, type Usage } from "../ipc/client";
import { More, Split, type Item } from "../Layout";
import { Confirm, Empty, Modal } from "../ui";
import { dropScreen, lastSize, pasteInto, TerminalPane } from "./Terminal";

export const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
const base = (dir: string) => dir.split(/[\\/]/).filter(Boolean).pop() ?? dir;
const plain = (s: string) => s.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");

export function ago(at: number) {
  const m = Math.floor((Date.now() - at) / 60000);
  if (m < 1) return "à l'instant";
  if (m < 60) return `il y a ${m} min`;
  if (m < 1440) return `il y a ${Math.floor(m / 60)} h`;
  const d = Math.floor(m / 1440);
  return d === 1 ? "hier" : d < 30 ? `il y a ${d} jours` : new Date(at).toLocaleDateString("fr-FR", { day: "numeric", month: "short", year: "numeric" });
}

function Move({ s, open, projects, onClose, onMove }: { s: Session; open?: boolean; projects: Project[]; onClose: () => void; onMove: (p: Place) => void }) {
  const others = projects.filter((p) => p.detected.exists && !same(p.dir, s.dir));
  const [to, setTo] = useState(others[0]?.id ?? "");
  return (
    <Modal title="Transférer la session" onClose={onClose}>
      <h2>Transférer « {s.title} »</h2>
      <p>La conversation passe dans l'autre dossier et disparaît de {base(s.dir)}. Tes fichiers ne bougent pas.{open && " Elle se ferme un instant, puis reprend dans le nouveau dossier."}</p>
      <label className="field">Vers
        <select value={to} onChange={(e) => setTo(e.target.value)}>
          {others.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
          <option value="">Choisir un autre dossier…</option>
        </select>
      </label>
      <p className="hint">Claude peut te demander si tu fais confiance à ce dossier : réponds dans le terminal.</p>
      <footer><button className="btn" onClick={onClose}>Annuler</button><button className="btn go" onClick={() => onMove(to ? { kind: "project", id: to } : { kind: "pick" })}>Transférer</button></footer>
    </Modal>
  );
}

/** Les sessions, relues régulièrement et dès qu'un terminal change. */
export function useSessions(snap: Snapshot) {
  const [sessions, setSessions] = useState<Session[] | null>(null);
  const load = useCallback(() => api.sessions().then(setSessions, () => setSessions((s) => s ?? [])), []);
  useEffect(() => {
    const t = setInterval(() => { if (!document.hidden) load(); }, 4000);
    return () => clearInterval(t);
  }, [load]);
  const terms = snap.terminals.map((t) => `${t.id}:${t.session}:${t.over}`).join();
  useEffect(() => { load(); }, [load, terms]);
  return { sessions, load };
}

type Term = Snapshot["terminals"][number];
export interface Desk { term: number | null; setTerm: (t: number | null) => void; start: (s: Start, p: Place) => Promise<boolean>; size: number; list: boolean; setList: (v: boolean) => void }

/** Dossier d'un terminal : celui de sa session, qui a pu être transférée. */
export const dirOf = (t: Term, sessions: Session[] | null) => sessions?.find((s) => s.id === t.session)?.dir ?? t.dir;

/** Un ou plusieurs terminaux, avec leur barre et leurs actions. */
export function Terminals({ snap, terms, sessions, load, desk, actions, lead }: {
  snap: Snapshot; terms: Term[]; sessions: Session[] | null; load: () => Promise<void>; desk: Desk; actions: Actions; lead?: ReactNode;
}) {
  const [closing, setClosing] = useState<Term | null>(null);
  const [moving, setMoving] = useState<{ t: Term; s: Session } | null>(null);
  const [busy, setBusy] = useState(false);
  const t = terms.find((x) => x.id === desk.term) ?? terms[0];
  // Ce terminal est sous les yeux : son signal est lu.
  const unread = t?.news ? t.id : null;
  useEffect(() => {
    const read = () => { if (unread != null && document.hasFocus()) api.readTerminal(unread).catch(() => {}); };
    read();
    addEventListener("focus", read);
    return () => removeEventListener("focus", read);
  }, [unread]);
  if (!t) return null;
  const session = sessions?.find((s) => s.id === t.session);
  const project = snap.projects.find((p) => same(p.dir, dirOf(t, sessions)));
  const title = (x: Term) => sessions?.find((s) => s.id === x.session)?.title ?? "Nouvelle session";

  const close = async (x: Term) => {
    setClosing(null);
    dropScreen(x.id);
    if (x.id === t.id) desk.setTerm(terms.find((o) => o.id !== x.id)?.id ?? null);
    await actions.run(() => api.closeTerminal(x.id));
    // Claude finit d'écrire avant de libérer la session.
    for (const ms of [0, 500, 1000]) { await new Promise((r) => setTimeout(r, ms)); await load(); }
  };
  const move = async ({ t: x, s }: { t: Term; s: Session }, to: Place) => {
    setMoving(null);
    setBusy(true);
    dropScreen(x.id);
    await actions.run(() => api.closeTerminal(x.id));
    for (let i = 0; i < 20; i++) {
      if (!(await api.sessions().catch(() => [])).find((o) => o.id === s.id)?.pid) break;
      await new Promise((r) => setTimeout(r, 500));
    }
    // Choix du dossier annulé : la session revient où elle était.
    if (!(await desk.start({ kind: "move", session: s.id }, to))) await desk.start({ kind: "resume", session: s.id }, { kind: "own" });
    setBusy(false);
  };
  const share = (p: Project) => actions.run(async () => {
    const lines = (await api.logs(p.id, 0, 0)).lines.filter((l) => l.trim()).slice(-60);
    if (!lines.length) throw `${p.name} n'a encore rien affiché.`;
    pasteInto(t.id, `${p.phase.kind === "failed" ? `${p.name} est en erreur : ${p.phase.message}\n` : ""}Voici la fin de la sortie de ${p.name} :\n\n${lines.join("\n")}\n`);
  });
  const failed = project?.phase.kind === "failed";
  const items: Item[] = [
    ...(project && !failed ? [{ label: "Coller la sortie du projet", hint: "Tu relis, puis tu envoies avec Entrée", disabled: t.over, go: () => { share(project); } }] : []),
    ...(session ? [{ label: "Transférer dans un autre dossier", disabled: busy || t.over, go: () => setMoving({ t, s: session }) }] : []),
    // Dans un projet, ces éditeurs sont déjà dans le menu du projet.
    ...(session && lead ? snap.editors.map((e) => ({ label: e === "code" ? "Ouvrir dans VS Code" : "Ouvrir dans Antigravity", go: () => { actions.run(() => api.openSessionFolder(session.id, e)); } })) : []),
  ];

  return (
    <div className="desk">
      <header>
        {lead}
        <div className="terms">
          {terms.map((x) => (
            <span key={x.id} className="term" data-on={x.id === t.id || undefined}>
              <button aria-pressed={x.id === t.id} title={`${title(x)}\n${dirOf(x, sessions)}`} onClick={() => desk.setTerm(x.id)}><i className="dot" data-state={x.over ? "stopped" : x.news ? "starting" : "running"} />{title(x)}{x.over ? " (terminée)" : x.id !== t.id && x.news === "ask" ? " (attend ton accord)" : x.id !== t.id && x.news === "done" ? " (a fini)" : ""}</button>
              <button aria-label={`Fermer ${title(x)}`} onClick={() => (x.over ? close(x) : setClosing(x))}>×</button>
            </span>
          ))}
        </div>
        {t.context != null && (
          <span className="context" data-high={t.context >= 80 || undefined} title="Part de la mémoire de travail de Claude déjà remplie">Contexte {Math.round(t.context)} %
            <i role="meter" aria-label="Contexte utilisé" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(t.context)}><i style={{ width: `${t.context}%` }} /></i>
          </span>
        )}
        {project && failed && <button className="btn" disabled={t.over} title="Colle les dernières lignes affichées par le projet. Tu relis, puis tu envoies avec Entrée." onClick={() => share(project)}>Coller l'erreur</button>}
        <More label="Actions de la session" items={items} />
      </header>
      <TerminalPane key={t.id} id={t.id} size={desk.size} onError={(e) => actions.run(() => Promise.reject(e))} />
      {moving && <Move s={moving.s} open projects={snap.projects} onClose={() => setMoving(null)} onMove={(p) => move(moving, p)} />}
      {closing && (
        <Confirm title="Fermer cette session ?" action="Fermer" onClose={() => setClosing(null)} onConfirm={() => close(closing)}>
          <p>Si Claude travaille, il s'arrête. La conversation est gardée : tu pourras la continuer.</p>
        </Confirm>
      )}
    </div>
  );
}

/** Bouton d'une session : l'afficher, la copier si elle est ouverte ailleurs, sinon la continuer. */
function Resume({ s, snap, busy, desk, begin }: { s: Session; snap: Snapshot; busy: boolean; desk: Desk; begin: (s: Start, p: Place) => void }) {
  const here = snap.terminals.find((t) => t.session === s.id && !t.over);
  if (here) return <button className="btn" onClick={() => desk.setTerm(here.id)}>Afficher</button>;
  if (s.pid) return <button className="btn" disabled={busy} title="Continuer dans une copie : deux fenêtres sur la même session perdraient des messages." onClick={() => begin({ kind: "fork", session: s.id }, { kind: "own" })}>Copier</button>;
  return <button className="btn" disabled={busy || !s.exists} onClick={() => begin({ kind: "resume", session: s.id }, { kind: "own" })}>Continuer</button>;
}

/** Claude dans un projet : son terminal s'il est ouvert, sinon ses dernières sessions. */
export function ProjectClaude({ p, snap, desk, actions }: { p: Project; snap: Snapshot; desk: Desk; actions: Actions }) {
  const { sessions, load } = useSessions(snap);
  const [busy, setBusy] = useState(false);
  const begin = async (s: Start, to: Place) => { setBusy(true); await desk.start(s, to); setBusy(false); load(); };
  const terms = snap.terminals.filter((t) => same(dirOf(t, sessions), p.dir));
  if (terms.length) return <Terminals snap={snap} terms={terms} sessions={sessions} load={load} desk={desk} actions={actions} />;
  const last = sessions?.filter((s) => same(s.dir, p.dir)).slice(0, 4) ?? [];
  return (
    <div className="empty">
      <h2>{last.length ? `Reprends ${p.name} avec Claude` : `Travaille sur ${p.name} avec Claude`}</h2>
      {!sessions ? <p>Lecture des sessions…</p> : last.length > 0 && (
        <ul className="recent">
          {last.map((s) => <li key={s.id}><span><strong>{s.title}</strong><small>{ago(s.updated)}{s.pid ? ", ouverte ailleurs" : ""}</small></span><Resume s={s} snap={snap} busy={busy} desk={desk} begin={begin} /></li>)}
        </ul>
      )}
      <button className="btn go" disabled={busy || !p.detected.exists} onClick={() => begin({ kind: "new" }, { kind: "project", id: p.id })}>Nouvelle session</button>
    </div>
  );
}

export function ClaudeView({ snap, dir, setDir, desk, actions }: { snap: Snapshot; dir: string; setDir: (d: string) => void; desk: Desk; actions: Actions }) {
  const { sessions, load } = useSessions(snap);
  const [open, setOpen] = useState<string | null>(null);
  const [q, setQ] = useState("");
  const [moving, setMoving] = useState<Session | null>(null);
  const [busy, setBusy] = useState(false);

  const dirs = useMemo(() => {
    const seen = new Map<string, string>();
    for (const p of snap.projects) seen.set(p.dir.toLowerCase(), p.dir);
    for (const s of sessions ?? []) if (s.exists && !seen.has(s.dir.toLowerCase())) seen.set(s.dir.toLowerCase(), s.dir);
    return [...seen.values()];
  }, [snap.projects, sessions]);
  const nameOf = (d: string) => snap.projects.find((p) => same(p.dir, d))?.name ?? base(d);
  const words = plain(q).split(/\s+/).filter(Boolean);
  const shown = (sessions ?? []).filter((s) => (!dir || same(s.dir, dir)) && words.every((w) => plain(`${s.title} ${s.dir}`).includes(w)));

  const begin = async (s: Start, p: Place) => {
    setBusy(true);
    const ok = await desk.start(s, p);
    setBusy(false);
    // Petite fenêtre : le terminal a besoin de toute la largeur.
    if (ok && innerWidth < 1000) desk.setList(false);
    load();
  };
  const fresh = () => {
    const p = snap.projects.find((x) => same(x.dir, dir));
    const s = sessions?.find((x) => same(x.dir, dir));
    begin({ kind: "new" }, !dir ? { kind: "pick" } : p ? { kind: "project", id: p.id } : s ? { kind: "session", session: s.id } : { kind: "pick" });
  };
  const wide = desk.list || !snap.terminals.length;

  return (
    <Split list={wide && (
        <section className="pan side" aria-label="Sessions">
          <header>
            <input type="search" aria-label="Chercher une session" placeholder="Chercher une session" value={q} onChange={(e) => setQ(e.target.value)} />
            <select aria-label="Dossier" value={dirs.find((d) => same(d, dir)) ?? ""} onChange={(e) => setDir(e.target.value)}>
              <option value="">Tous les dossiers</option>
              {dirs.map((d) => <option key={d} value={d}>{nameOf(d)}</option>)}
            </select>
          </header>
          {!sessions ? <p className="loading">Lecture des sessions…</p> : !shown.length ? (
            <p className="loading">{q ? `Aucune session ne correspond à « ${q} ».` : dir ? `Aucune session dans ${nameOf(dir)} pour l'instant.` : "Aucune session Claude sur cette machine."}</p>
          ) : (
            <ul className="cards">
              {shown.map((s) => {
                const here = snap.terminals.some((t) => t.session === s.id && !t.over);
                return (
                  <li key={s.id} className="talk" data-open={open === s.id || undefined}>
                    <button className="session" aria-expanded={open === s.id} onClick={() => setOpen(open === s.id ? null : s.id)}>
                      <strong>{s.title}</strong>
                      <small className={s.exists ? "" : "bad"} title={s.dir}>{!s.exists ? `Dossier disparu : ${base(s.dir)}` : dir ? ago(s.updated) : `${nameOf(s.dir)}, ${ago(s.updated)}`}</small>
                      {(here || s.pid) && <span className="state" data-state={here ? "running" : "starting"}>{here ? "Ouverte ici" : "Ouverte ailleurs"}</span>}
                    </button>
                    <Resume s={s} snap={snap} busy={busy} desk={desk} begin={begin} />
                    {open === s.id && (
                      <div className="more">
                        <p className="path">{s.dir}</p>
                        <div className="row">
                          <button className="quiet" disabled={busy || s.pid != null || here} title={s.pid ? "Ferme d'abord cette session." : undefined} onClick={() => setMoving(s)}>Transférer</button>
                          {s.exists && snap.editors.map((e) => <button key={e} className="quiet" onClick={() => actions.run(() => api.openSessionFolder(s.id, e))}>{e === "code" ? "VS Code" : "Antigravity"}</button>)}
                        </div>
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
          <button className="btn go wide" disabled={busy} title={dir ? undefined : "Choisir un dossier et commencer une session"} onClick={fresh}>{dir ? `Nouvelle session dans ${nameOf(dir)}` : "Nouvelle session…"}</button>
        </section>
      )}>
      <section className="pan" aria-label="Terminal">
        {snap.terminals.length ? (
          <Terminals snap={snap} terms={snap.terminals} sessions={sessions} load={load} desk={desk} actions={actions}
            lead={<button className="quiet" aria-expanded={desk.list} onClick={() => desk.setList(!desk.list)}>{desk.list ? "Masquer la liste" : "Sessions"}</button>} />
        ) : (
          <Empty title="Travaille avec Claude ici">
            <p>Continue une session de la liste, ou commences-en une nouvelle. Elle reste ouverte quand tu changes de vue.</p>
          </Empty>
        )}
      </section>
      {moving && <Move s={moving} projects={snap.projects} onClose={() => setMoving(null)} onMove={(p) => { setMoving(null); begin({ kind: "move", session: moving.id }, p); }} />}
    </Split>
  );
}

/** Heure de remise à zéro, avec la date quand ce n'est pas aujourd'hui. */
function until(resets: number) {
  const d = new Date(resets * 1000);
  const hour = d.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
  return d.toDateString() === new Date().toDateString() ? `à ${hour}` : `${d.toLocaleDateString("fr-FR", { weekday: "short", day: "numeric", month: "short" })} à ${hour}`;
}

function Meter({ label, w }: { label: string; w: { used: number; resets: number } }) {
  const n = Math.round(w.used);
  return (
    <div className="meter" data-high={n >= 80 || undefined} title={`Remise à zéro : ${until(w.resets)}`}>
      <span>{label}</span><b>{n} %</b>
      <i role="meter" aria-label={`Utilisation sur ${label}`} aria-valuemin={0} aria-valuemax={100} aria-valuenow={n}><i style={{ width: `${n}%` }} /></i>
      <small>Remise à zéro<br />{until(w.resets)}</small>
    </div>
  );
}

/** Compte et utilisation, en bas de la barre latérale. L'adresse reste masquée tant qu'on ne la demande pas. */
export function ClaudeCorner({ usage, onOpen }: { usage: Usage | null; onOpen: () => void }) {
  const [a, setA] = useState<ClaudeAccount | null>(null);
  const [shown, setShown] = useState(false);
  useEffect(() => {
    const load = () => { api.account(false).then(setA, () => {}); };
    load();
    const t = setInterval(load, 60000);
    return () => clearInterval(t);
  }, []);
  if (!a?.installed) return null;
  if (!a.loggedIn) return <button className="corner quiet" onClick={onOpen}>Claude : non connecté</button>;
  return (
    <div className="corner">
      <button className="quiet" aria-expanded={shown} title={shown ? "Masquer l'adresse" : "Montrer l'adresse du compte"} onClick={() => { setShown(!shown); if (!shown) api.account(true).then(setA, () => {}); }}>
        Claude {a.plan && a.plan[0].toUpperCase() + a.plan.slice(1)}
      </button>
      {shown && <p className="mail">{a.email || "Adresse inconnue"}</p>}
      {usage?.fiveHour && <Meter label="5 heures" w={usage.fiveHour} />}
      {usage?.sevenDay && <Meter label="7 jours" w={usage.sevenDay} />}
      <p className="when">{usage ? `Relevé ${ago(usage.at)}` : "Utilisation connue après un premier échange ici."}</p>
    </div>
  );
}

export { lastSize };
