import { useCallback, useEffect, useState } from "react";
import type { Actions } from "../App";
import { api, type Container, type Snapshot, type Storage } from "../ipc/client";
import { Confirm, Empty, LogsModal } from "../ui";

type Tab = "containers" | "images" | "volumes" | "clean";
interface Target { kind: "container" | "image" | "volume"; target: string; label: string; detail: string }

const KIND = { container: "Conteneur arrêté", image: "Image inutilisée", volume: "Volume sans conteneur" };

const UNITS: Record<string, [string, string]> = {
  second: ["seconde", "secondes"], minute: ["minute", "minutes"], hour: ["heure", "heures"], day: ["jour", "jours"],
  week: ["semaine", "semaines"], month: ["mois", "mois"], year: ["an", "ans"],
};

/** « Exited (0) 4 weeks ago » devient « Terminé il y a 4 semaines ». Une forme inconnue reste telle quelle. */
function when(s: string): string {
  const span = (t: string) => {
    const x = t.replace(/^Less than an? (second)$/, "1 $1").replace(/^About an? /, "1 ").replace(/^About /, "").match(/^(\d+) (second|minute|hour|day|week|month|year)s?$/);
    return x && `${x[1]} ${UNITS[x[2]][Number(x[1]) > 1 ? 1 : 0]}`;
  };
  const health: Record<string, string> = { healthy: ", en bonne santé", unhealthy: ", en mauvaise santé", "health: starting": ", vérification en cours" };
  if (s === "Created") return "Jamais démarré";
  const up = s.match(/^Up (.+?)(?: \((.+)\))?$/);
  if (up && span(up[1]) && (!up[2] || health[up[2]])) return `Depuis ${span(up[1])}${up[2] ? health[up[2]] : ""}`;
  const end = s.match(/^Exited \((\d+)\) (.+) ago$/);
  if (end && span(end[2])) return `${end[1] === "0" ? "Terminé" : `Interrompu (code ${end[1]})`} il y a ${span(end[2])}`;
  const old = s.match(/^(.+) ago$/);
  return old && span(old[1]) ? `Il y a ${span(old[1])}` : s;
}

/** Rien n'est purgé en bloc : seuls les éléments cochés sont supprimés, un par un. */
function Clean({ items, actions, reload }: { items: Target[]; actions: Actions; reload: () => void }) {
  // Les volumes contiennent des données : jamais cochés d'avance.
  const [off, setOff] = useState<Set<string>>(new Set());
  const [on, setOn] = useState<Set<string>>(new Set());
  const [ask, setAsk] = useState(false);
  const [busy, setBusy] = useState(false);
  const key = (t: Target) => t.kind + t.target;
  const checked = (t: Target) => (t.kind === "image" ? !off.has(key(t)) : on.has(key(t)));
  const flip = (t: Target) => {
    const [s, set] = t.kind === "image" ? [off, setOff] as const : [on, setOn] as const;
    const n = new Set(s);
    if (!n.delete(key(t))) n.add(key(t));
    set(n);
  };
  const chosen = items.filter(checked);
  const volumes = chosen.filter((t) => t.kind === "volume").length;
  const clean = async () => {
    setAsk(false);
    setBusy(true);
    // Conteneurs d'abord : ils libèrent images et volumes.
    for (const kind of ["container", "image", "volume"] as const)
      for (const t of chosen.filter((x) => x.kind === kind))
        if (!(await actions.run(() => api.dockerDelete(t.kind, t.target, t.label)))) { setBusy(false); reload(); return; }
    setBusy(false);
    reload();
  };
  if (!items.length) return <Empty title="Rien à nettoyer"><p>Tous les conteneurs, images et volumes sont utilisés.</p></Empty>;
  return (
    <>
      <p className="note">Coche ce que tu veux supprimer. Une image se retélécharge ; le contenu d'un volume est perdu pour de bon.</p>
      <table>
        <thead><tr><th><span className="sr">Supprimer</span></th><th>Élément</th><th>Type</th><th>Détail</th></tr></thead>
        <tbody>
          {items.map((t) => (
            <tr key={key(t)}>
              <td className="pick"><label className="check"><input type="checkbox" checked={checked(t)} disabled={busy} onChange={() => flip(t)} /><span className="sr">{t.label}</span></label></td>
              <td><strong>{t.label}</strong></td>
              <td className={t.kind === "volume" ? "bad" : ""}>{KIND[t.kind]}</td>
              <td>{t.detail}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="bar"><button className="btn stop" disabled={!chosen.length || busy} onClick={() => setAsk(true)}>{busy ? "Suppression…" : `Supprimer la sélection (${chosen.length})`}</button></div>
      {ask && (
        <Confirm title={`Supprimer ${chosen.length} élément${chosen.length > 1 ? "s" : ""} ?`} action="Supprimer" onClose={() => setAsk(false)} onConfirm={clean}>
          <p>{chosen.map((t) => t.label).join(", ")}</p>
          {volumes > 0 && <p className="bad">{volumes === 1 ? "Un volume est sélectionné : ses données seront perdues." : `${volumes} volumes sont sélectionnés : leurs données seront perdues.`}</p>}
        </Confirm>
      )}
    </>
  );
}

export function DockerView({ docker, actions }: { docker: Snapshot["docker"]; actions: Actions }) {
  const [tab, setTab] = useState<Tab>("containers");
  const [logs, setLogs] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [opening, setOpening] = useState(false);
  const [storage, setStorage] = useState<Storage | null>(null);
  const on = docker.engine === "on";
  const shape = docker.containers.map((c) => c.id + c.running).join();
  const { run } = actions;
  const reload = useCallback(() => { run(async () => setStorage(await api.dockerStorage())); }, [run]);
  useEffect(() => { if (on && tab !== "containers") reload(); }, [on, tab, shape, reload]);

  const set = async (c: Container) => {
    setBusy(c.name);
    await run(() => api.setContainer(c.name, !c.running));
    setBusy(null);
  };
  if (docker.engine === "absent") return <Empty title="Docker n'est pas installé"><p>Portique fonctionne sans. Installe Docker Desktop pour gérer tes conteneurs ici.</p></Empty>;
  if (docker.engine === "starting") {
    return (
      <Empty title="Docker démarre">
        <p>La liste apparaîtra ici dès qu'il répond. Si cela dure plus de quelques minutes, sa fenêtre indique ce qui le bloque.</p>
        <button className="btn" onClick={() => run(api.openDocker)}>Voir la fenêtre de Docker</button>
      </Empty>
    );
  }
  if (!on) {
    return (
      <Empty title="Docker est éteint">
        <p>{opening ? "Docker Desktop s'ouvre. Compte une minute environ, la liste apparaîtra ici." : "Portique l'ouvre aussi de lui-même quand un projet en a besoin."}</p>
        <button className="btn go" disabled={opening} onClick={async () => setOpening(await run(api.openDocker))}>Ouvrir Docker Desktop</button>
      </Empty>
    );
  }
  const items: Target[] = [
    ...docker.containers.filter((c) => !c.running).map((c) => ({ kind: "container" as const, target: c.name, label: c.name, detail: when(c.status) })),
    ...(storage?.images ?? []).filter((i) => !i.used).map((i) => ({ kind: "image" as const, target: i.id, label: i.name === "Sans nom" ? `Image ${i.id.slice(7, 19)}` : i.name, detail: i.size })),
    ...(storage?.volumes ?? []).filter((v) => !v.used).map((v) => ({ kind: "volume" as const, target: v.name, label: v.name, detail: "Contient des données" })),
  ];
  return (
    <section className="page">
      <header>
        <h1>Docker</h1>
        <div className="tabs">
          {([["containers", "Conteneurs"], ["images", "Images"], ["volumes", "Volumes"], ["clean", "Nettoyer"]] as [Tab, string][]).map(([t, l]) => <button key={t} aria-pressed={tab === t} onClick={() => setTab(t)}>{l}</button>)}
        </div>
      </header>
      {tab === "containers" && (!docker.containers.length ? <Empty title="Aucun conteneur"><p>Lance un projet avec Docker Compose, ses conteneurs apparaîtront ici.</p></Empty> : (
        <table>
          <thead><tr><th>Conteneur</th><th>État</th><th>Port</th><th><span className="sr">Actions</span></th></tr></thead>
          <tbody>
            {docker.containers.map((c) => (
              <tr key={c.id}>
                <td><strong>{c.name}</strong><small>{c.image}</small></td>
                <td><span className="state" data-state={c.running ? "running" : "stopped"}>{c.running ? "En marche" : "Arrêté"}</span><small>{when(c.status)}</small></td>
                <td className="num">{c.ports.join(", ")}</td>
                <td className="acts">
                  <button className="btn" onClick={() => setLogs(c.name)}>Journaux</button>
                  <button className={`btn ${c.running ? "" : "go"}`} disabled={busy !== null} onClick={() => set(c)}>{busy === c.name ? "En cours…" : c.running ? "Arrêter" : "Démarrer"}</button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      ))}
      {tab !== "containers" && !storage && <p className="note">Lecture de Docker…</p>}
      {tab === "images" && storage && (!storage.images.length ? <Empty title="Aucune image" /> : (
        <table>
          <thead><tr><th>Image</th><th>Taille</th><th>Créée</th><th>Utilisée</th></tr></thead>
          <tbody>{storage.images.map((i) => <tr key={i.id + i.name}><td><strong>{i.name}</strong><small>{i.id.slice(7, 19)}</small></td><td>{i.size}</td><td>{when(i.created)}</td><td>{i.used ? "Oui" : "Non"}</td></tr>)}</tbody>
        </table>
      ))}
      {tab === "volumes" && storage && (!storage.volumes.length ? <Empty title="Aucun volume" /> : (
        <table>
          <thead><tr><th>Volume</th><th>Utilisé par un conteneur</th></tr></thead>
          <tbody>{storage.volumes.map((v) => <tr key={v.name}><td><strong>{v.name}</strong></td><td>{v.used ? "Oui" : "Non"}</td></tr>)}</tbody>
        </table>
      ))}
      {tab === "clean" && storage && <Clean items={items} actions={actions} reload={reload} />}
      {logs && <LogsModal name={logs} load={() => api.containerLogs(logs)} empty="Ce conteneur n'a rien écrit." onClose={() => setLogs(null)} />}
    </section>
  );
}
