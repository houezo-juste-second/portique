import { useEffect, useRef, useState } from "react";
import type { Actions } from "../App";
import { api, type Found, type Level, type Package, type PackageInfo, type Project } from "../ipc/client";
import { Confirm, Empty, Modal } from "../ui";

const RISK: Record<string, string> = { info: "Faille mineure", low: "Faille mineure", moderate: "Faille moyenne", high: "Faille grave", critical: "Faille critique" };
const size = (n: number) => n < 1e6 ? `${Math.ceil(n / 1e3)} Ko` : `${(n / 1e6).toLocaleString("fr-FR", { maximumFractionDigits: 1 })} Mo`;
const major = (v: string) => v.split(".")[0] === "0" ? v.split(".").slice(0, 2).join(".") : v.split(".")[0];

function Install({ level, project, name, version, current, dev: wasDev, onClose, onDone, actions }: {
  level: Level; project: Project; name: string; version: string; current?: string | null; dev?: boolean; onClose: () => void; onDone: () => void; actions: Actions;
}) {
  const [info, setInfo] = useState<PackageInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [dev, setDev] = useState(wasDev ?? false);
  const [busy, setBusy] = useState(false);
  const [check, setCheck] = useState(true);
  useEffect(() => { api.packageInfo(name, version).then(setInfo, (e) => setError(String(e))); }, [name, version]);
  const go = async () => {
    setBusy(true);
    setError(null);
    try { await api.installPackage(project.id, name, version, dev, check); onDone(); }
    catch (e) { setError(String(e)); setBusy(false); }
  };
  return (
    <Modal title={`Installer ${name}`} onClose={() => { if (!busy) onClose(); }}>
      <h2>{current ? `${name} : ${current} vers ${version}` : `${name} ${version}`}</h2>
      {info?.description && <p>{info.description}</p>}
      <dl>
        <dt>Source</dt><dd>Registre npm</dd>
        <dt>Publié par</dt><dd>{info ? info.publisher || "Inconnu" : "Lecture…"}</dd>
        <dt>Licence</dt><dd>{info?.license || "Non précisée"}</dd>
        {!!info?.size && <><dt>Taille</dt><dd>{size(info.size)}</dd></>}
        <dt>Projet</dt><dd>{project.name}</dd>
      </dl>
      {current && major(current) !== major(version) && <p className="warn">Changement de version majeure : ton code peut avoir besoin d'être adapté.</p>}
      {info?.deprecated && <p className="bad">Abandonné par son auteur : {info.deprecated}</p>}
      {info?.installScript && <p className="warn">Ce paquet a un script d'installation. Portique ne l'exécute pas : s'il en a besoin, lance l'installation toi-même.</p>}
      {!current && <label className="check"><input type="checkbox" checked={dev} onChange={(e) => setDev(e.target.checked)} /><span>Seulement pour le développement</span></label>}
      {level === "ask" && <label className="check"><input type="checkbox" checked={check} onChange={(e) => setCheck(e.target.checked)} /><span>Vérifier avec HoneyClone qu'il n'est pas un malware connu</span></label>}
      {error && <p className="bad" role="alert">{error}</p>}
      <footer>
        <button className="btn" disabled={busy} onClick={onClose}>Annuler</button>
        {!project.trusted
          ? <button className="btn go" onClick={() => { onClose(); actions.go("projects"); }}>Approuver le projet d'abord</button>
          : <button className="btn go" disabled={busy || !info} onClick={go}>{busy ? "Installation…" : current ? "Mettre à jour" : "Installer"}</button>}
      </footer>
    </Modal>
  );
}

export function PackagesView({ projects, level, actions }: { projects: Project[]; level: Level; actions: Actions }) {
  const node = projects.filter((p) => p.detected.exists && Object.keys(p.detected.scripts).length);
  const [id, setId] = useState<string | null>(null);
  const project = node.find((p) => p.id === id) ?? node[0];
  const [list, setList] = useState<Package[]>([]);
  const [state, setState] = useState<"checking" | "done" | string>("checking");
  const [q, setQ] = useState("");
  const [found, setFound] = useState<Found[] | null>(null);
  const [searching, setSearching] = useState(false);
  const [ask, setAsk] = useState<{ name: string; version: string; current?: string | null; dev?: boolean } | null>(null);
  const [drop, setDrop] = useState<string | null>(null);
  const [turn, setTurn] = useState(0);
  const last = useRef(0);
  const pid = project?.id;

  useEffect(() => {
    if (!pid) return;
    let live = true;
    setState("checking");
    api.listPackages(pid).then((l) => { if (live) setList(l); }, () => {});
    api.checkPackages(pid).then((l) => { if (live) { setList(l); setState("done"); } }, (e) => { if (live) setState(String(e)); });
    return () => { live = false; };
  }, [pid, turn]);

  if (!project) return <Empty title="Aucun projet Node"><p>Ajoute un projet avec un package.json pour gérer ses paquets ici.</p><button className="btn go" onClick={actions.add}>Ajouter un projet</button></Empty>;

  const search = async () => {
    const mine = ++last.current;
    setSearching(true);
    await actions.run(async () => { const r = await api.searchPackages(q); if (mine === last.current) setFound(r); });
    if (mine === last.current) setSearching(false);
  };
  const late = list.filter((p) => p.latest).length;
  const risky = list.filter((p) => p.risk).length;
  // Ce qui demande une décision d'abord : failles, puis retards.
  const sorted = [...list].sort((a, b) => Number(!!b.risk) - Number(!!a.risk) || Number(!!b.latest) - Number(!!a.latest) || a.name.localeCompare(b.name));
  return (
    <section className="page">
      <header>
        <h1>Paquets</h1>
        <label className="pick-project"><span>Projet</span><select value={project.id} onChange={(e) => { setId(e.target.value); setList([]); }}>{node.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</select></label>
      </header>
      <form className="find" onSubmit={(e) => { e.preventDefault(); search(); }}>
        <input type="search" aria-label="Chercher un paquet sur npm" placeholder="Chercher un paquet sur npm" value={q} onChange={(e) => { setQ(e.target.value); if (!e.target.value) { last.current++; setSearching(false); setFound(null); } }} />
        <button className="btn" disabled={!q.trim() || searching}>{searching ? "Recherche…" : "Chercher"}</button>
      </form>
      {found ? (
        !found.length ? <Empty title="Aucun paquet trouvé"><p>Essaie un autre mot.</p></Empty> : (
          <table>
            <thead><tr><th>Paquet</th><th>Version</th><th>Publié par</th><th><span className="sr">Actions</span></th></tr></thead>
            <tbody>{found.map((f) => {
              const have = list.some((p) => p.name === f.name);
              return <tr key={f.name}><td><strong>{f.name}</strong><small>{f.description}</small></td><td className="nowrap">{f.version}</td><td>{f.publisher}</td><td className="acts">{have ? "Déjà installé" : <button className="btn" onClick={() => setAsk({ name: f.name, version: f.version })}>Installer</button>}</td></tr>;
            })}</tbody>
          </table>
        )
      ) : (
        <>
          <p className={`note ${state !== "checking" && state !== "done" ? "bad" : ""}`} role="status">
            {state === "checking" ? "Comparaison avec le registre npm…" : state !== "done" ? state
              : !list.length ? "Ce projet n'a aucun paquet." : `${late ? `${late} mise${late > 1 ? "s" : ""} à jour disponible${late > 1 ? "s" : ""}` : "Tout est à jour"}${risky ? `, ${risky} paquet${risky > 1 ? "s" : ""} avec une faille connue` : ""}.`}
          </p>
          {list.length > 0 && (
            <table>
              <thead><tr><th>Paquet</th><th>Installé</th><th>Disponible</th><th><span className="sr">Actions</span></th></tr></thead>
              <tbody>{sorted.map((p) => (
                <tr key={p.name}>
                  <td><strong>{p.name}</strong>{(p.risk || p.dev) && <small>{p.risk && <span className="bad">{RISK[p.risk] ?? "Faille connue"}</span>}{p.risk && p.dev && ", "}{p.dev && "développement"}</small>}</td>
                  <td className="nowrap">{p.current ?? "Pas installé"}</td>
                  <td className="nowrap">{p.latest ?? ""}</td>
                  <td className="acts">
                    {p.latest && <button className="btn go" onClick={() => setAsk({ name: p.name, version: p.latest!, current: p.current ?? "version absente", dev: p.dev })}>Mettre à jour</button>}
                    <button className="btn" onClick={() => setDrop(p.name)}>Retirer</button>
                  </td>
                </tr>
              ))}</tbody>
            </table>
          )}
        </>
      )}
      {ask && <Install level={level} project={project} {...ask} actions={actions} onClose={() => setAsk(null)} onDone={() => { setAsk(null); setFound(null); setQ(""); setTurn((t) => t + 1); }} />}
      {drop && <Confirm title={`Retirer ${drop} ?`} action="Retirer" onClose={() => setDrop(null)} onConfirm={async () => { const n = drop; setDrop(null); if (await actions.run(() => api.removePackage(project.id, n))) setTurn((t) => t + 1); }}><p>Il sera enlevé de package.json et de node_modules dans {project.name}.</p></Confirm>}
    </section>
  );
}
