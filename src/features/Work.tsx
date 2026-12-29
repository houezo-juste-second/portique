import { useCallback, useEffect, useState } from "react";
import type { Actions } from "../App";
import { api, type GitChange, type GitState, type Project } from "../ipc/client";
import { Empty } from "../ui";
import { ProjectOutput } from "./Projects";

const plural = (n: number, one: string, many: string) => `${n} ${n > 1 ? many : one}`;

/** Résumé en une ligne, vide quand il n'y a rien à faire. */
export function gitText(g: GitState | null) {
  if (!g) return "";
  return [g.changed && plural(g.changed, "fichier modifié", "fichiers modifiés"), g.ahead && `${g.ahead} à envoyer`, g.behind && `${g.behind} à récupérer`].filter(Boolean).join(", ");
}

/** Texte montré, puis renvoyé au cœur : ce qui s'exécute est exactement ce qui a été lu. */
const bodyOf = (p: Project, s: string) => [`pre${s}`, s, `post${s}`].map((n) => p.detected.scripts[n]).filter((x) => x != null).join("\n");

export function Commands({ p, actions }: { p: Project; actions: Actions }) {
  const [shown, setShown] = useState<string | null>(null);
  const names = Object.keys(p.detected.scripts);
  if (!names.length) return <Empty title="Aucune commande"><p>{p.name} n'a pas de scripts dans un fichier package.json.</p></Empty>;
  // pre… et post… partent avec leur commande : les montrer à part ferait double emploi.
  const list = names.filter((n) => !/^(pre|post)/.test(n) || !names.includes(n.replace(/^(pre|post)/, "")));
  const all = ["", ...list];
  const task = (s: string) => p.tasks.find((t) => t.script === s);
  const latest = [...p.tasks].sort((a, b) => b.at - a.at)[0]?.script ?? null;
  const open = shown ?? latest;
  const run = (s: string) => { setShown(s); actions.run(() => api.runScript(p.id, s, s ? bodyOf(p, s) : "")); };
  return (
    <div className="commands" data-open={open != null || undefined}>
      <ul>
        {all.map((s) => {
          const t = task(s);
          const main = s !== "" && s === p.script;
          const up = main ? p.phase.kind === "running" || p.phase.kind === "starting" : t?.phase.kind === "running" || t?.phase.kind === "stopping";
          const said = main ? (up ? "En marche" : "") : !t ? "" : t.phase.kind === "failed" ? t.phase.message : t.phase.kind === "stopped" ? "Terminée" : "En cours";
          return (
            <li key={s} data-open={open === s || undefined}>
              <button className="session" disabled={!t && !main} title={t || main ? "Voir la sortie" : undefined} onClick={() => (main ? actions.select(p.id, "output") : setShown(s))}>
                <strong>{s || "Installer les dépendances"}</strong>
                <code>{s ? bodyOf(p, s) : `${p.detected.pm} install`}</code>
              </button>
              {said && <span className="state" data-state={t?.phase.kind === "failed" && !main ? "failed" : up ? "running" : "stopped"}>{said}</span>}
              {up
                ? <button className="btn" onClick={() => (main ? actions.stop(p) : actions.run(() => api.stopScript(p.id, s)))}>Arrêter</button>
                : <button className="btn" disabled={s !== "" && p.detected.needsInstall && !main} title={s && p.detected.needsInstall ? "Installe d'abord les dépendances." : undefined} onClick={() => (main ? actions.launch(p) : run(s))}>Lancer</button>}
            </li>
          );
        })}
      </ul>
      {open != null && task(open) && <section className="dock" aria-label="Sortie de la commande"><p className="hint">{open || "Installation"}</p><ProjectOutput key={open} p={p} script={open} /></section>}
    </div>
  );
}

const WHAT: Record<GitChange["state"], string> = { new: "Nouveau", changed: "Modifié", deleted: "Supprimé", renamed: "Renommé", conflict: "En conflit" };

export function GitPane({ p, actions }: { p: Project; actions: Actions }) {
  const [list, setList] = useState<GitChange[] | null>(null);
  const [off, setOff] = useState<Set<string>>(new Set());
  const [on, setOn] = useState<Set<string>>(new Set());
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState("");
  const g = p.git;
  const load = useCallback(() => api.gitChanges(p.id).then(setList, () => setList([])), [p.id]);
  useEffect(() => { load(); const t = setInterval(() => { if (!document.hidden) load(); }, 5000); return () => clearInterval(t); }, [load]);
  if (!g) return <Empty title="Pas encore suivi par git"><p>Demande à Claude de créer le dépôt git de {p.name}, puis reviens ici pour enregistrer et envoyer.</p></Empty>;
  // Un fichier qui ressemble à un secret n'est jamais coché d'avance.
  const picked = (c: GitChange) => c.state !== "conflict" && (c.secret ? on.has(c.path) : !off.has(c.path));
  const toggle = (c: GitChange) => {
    const [cur, set] = c.secret ? [on, setOn] as const : [off, setOff] as const;
    const next = new Set(cur);
    if (!next.delete(c.path)) next.add(c.path);
    set(next);
  };
  const paths = (list ?? []).filter(picked).map((c) => c.path);
  const work = async (label: string, f: () => Promise<unknown>) => { setBusy(label); const ok = await actions.run(f); await load(); setBusy(""); return ok; };
  const save = async (push: boolean) => {
    const ok = await work(push ? "Enregistrement et envoi…" : "Enregistrement…", async () => {
      await api.gitSave(p.id, message, paths);
      setMessage("");
      if (push) await api.gitSync(p.id, "push");
    });
    if (ok) setOn(new Set());
  };
  const ready = !busy && message.trim() !== "" && paths.length > 0;
  return (
    <div className="git">
      <header>
        <p><strong>{g.branch}</strong> {gitText(g) || (g.upstream ? "Tout est enregistré et envoyé" : "Tout est enregistré, jamais envoyé")}</p>
        <button className="quiet" disabled={!!busy} onClick={() => work("Vérification…", () => api.gitSync(p.id, "fetch"))}>Vérifier en ligne</button>
        {g.behind > 0 && <button className="btn" disabled={!!busy} onClick={() => work("Récupération…", () => api.gitSync(p.id, "pull"))}>Récupérer</button>}
        {(g.ahead > 0 || !g.upstream) && <button className="btn" disabled={!!busy} onClick={() => work("Envoi…", () => api.gitSync(p.id, "push"))}>Envoyer</button>}
      </header>
      {list && list.length > 0 ? (
        <>
          <ul>
            {list.map((c) => (
              <li key={c.path}><label className="check"><input type="checkbox" checked={picked(c)} disabled={c.state === "conflict"} onChange={() => toggle(c)} /><span>{c.path}{c.secret && <small className="bad">Contient peut-être un secret : à ne pas envoyer sans vérifier.</small>}</span></label><span className="hint">{WHAT[c.state]}</span></li>
            ))}
          </ul>
          <form onSubmit={(e) => { e.preventDefault(); if (ready) save(true); }}>
            <input aria-label="Ce que tu as changé" placeholder="Ce que tu as changé" value={message} maxLength={200} onChange={(e) => setMessage(e.target.value)} />
            <button type="button" className="btn" disabled={!ready} onClick={() => save(false)}>Enregistrer</button>
            <button className="btn go" disabled={!ready}>Enregistrer et envoyer</button>
          </form>
        </>
      ) : <p className="loading">{list ? "Aucun fichier modifié." : "Lecture…"}</p>}
      {busy && <p className="toast" role="status">{busy}</p>}
    </div>
  );
}
