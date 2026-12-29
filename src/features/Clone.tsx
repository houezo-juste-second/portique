import { useEffect, useRef, useState } from "react";
import type { Actions } from "../App";
import { api, type CloneSource, type CloneView, type Level, type Verdict } from "../ipc/client";
import { Modal } from "../ui";

const repoName = (s: CloneSource) => (s.kind === "forge" ? s.repo : "");

function Reasons({ v }: { v: Verdict }) {
  return (
    <>
      {v.reasons.length > 0 && <ul className="reasons">{v.reasons.map((r) => <li key={r}>{r}</li>)}</ul>}
      {v.note && <p className="hint">{v.note}</p>}
    </>
  );
}

/** Choix du dépôt. Sans réglage contraire, il n'y a rien à cocher pour être protégé. */
function Ask({ source, level, onClose, actions }: { source: CloneSource; level: Level; onClose: () => void; actions: Actions }) {
  const [check, setCheck] = useState(level !== "off");
  const [url, setUrl] = useState(source.kind === "link" ? source.url : "");
  const [thorough, setThorough] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const go = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setBusy(true);
    try {
      // Faux : le choix du dossier a été annulé, la fenêtre reste ouverte.
      if (await api.cloneStart(source.kind === "forge" ? source : { kind: "link", url }, check, thorough)) { await actions.run(async () => {}); return onClose(); }
    } catch (x) { setError(String(x)); }
    setBusy(false);
  };
  return (
    <Modal title="Cloner un dépôt" onClose={onClose}>
      <form className="stack" onSubmit={go}>
        <h2>{source.kind === "forge" ? `Cloner ${repoName(source)}` : "Cloner un dépôt"}</h2>
        {source.kind === "link" && <label className="field">Lien du dépôt<input autoFocus value={url} spellCheck={false} placeholder="https://github.com/nom/projet" onChange={(e) => setUrl(e.target.value)} /></label>}
        {level === "auto" && <p className="hint">HoneyClone lit le code avant qu'il n'arrive dans ton dossier. Rien n'est exécuté.</p>}
        {level === "ask" && <label className="check"><input type="checkbox" checked={check} onChange={(e) => setCheck(e.target.checked)} /><span>Le faire lire par HoneyClone<small>Quelques secondes. Rien n'est exécuté.</small></span></label>}
        {level === "off" && <p className="warn">Ce dépôt ne sera pas vérifié : HoneyClone est désactivé pour le clonage dans les Paramètres.</p>}
        {check && <label className="check"><input type="checkbox" checked={thorough} onChange={(e) => setThorough(e.target.checked)} /><span>L'essayer aussi dans la machine isolée<small>Plus sûr pour un inconnu. Compte plusieurs minutes.</small></span></label>}
        {error && <p className="bad" role="alert">{error}</p>}
        <footer><button type="button" className="btn" onClick={onClose}>Annuler</button><button className="btn go" disabled={busy || (source.kind === "link" && !url.trim())}>Choisir où le ranger</button></footer>
      </form>
    </Modal>
  );
}

/** Du choix au résultat. Pendant le travail, la fenêtre peut se ranger en bas de l'écran. */
export function CloneHost({ view, ask, level, setAsk, actions }: { level: Level; view: CloneView | null; ask: CloneSource | null; setAsk: (s: CloneSource | null) => void; actions: Actions }) {
  const [small, setSmall] = useState(false);
  const before = useRef<string | null>(null);
  const kind = view?.kind ?? null;
  useEffect(() => {
    // Le clonage a commencé : la fenêtre de choix laisse place à l'avancement.
    if (kind === "working" && before.current !== "working") { setAsk(null); setSmall(false); }
    if (kind !== "working") setSmall(false);
    before.current = kind;
  }, [kind, setAsk]);
  if (ask && kind !== "working" && kind !== "ask") return <Ask source={ask} level={level} onClose={() => setAsk(null)} actions={actions} />;
  if (!view) return null;
  const forget = () => { actions.run(() => api.cloneCancel()); };
  const decide = (a: "keep" | "drop" | "deep") => { actions.run(() => api.cloneDecide(a)); };
  if (view.kind === "working") {
    if (small) return <div className="toast task" role="status"><span>{view.name} : {view.step[0].toLowerCase() + view.step.slice(1)}</span><button className="quiet" onClick={() => setSmall(false)}>Voir</button></div>;
    return (
      <Modal title="Clonage" onClose={() => setSmall(true)}>
        <h2>{view.name}</h2>
        <p className="working" role="status"><i className="dot" data-state="starting" />{view.step}…</p>
        <p className="hint">Le projet attend à l'écart. Il n'arrive dans ton dossier qu'après la réponse.</p>
        <footer><button className="btn" onClick={forget}>Annuler le clonage</button><button className="btn go" onClick={() => setSmall(true)}>Continuer à travailler</button></footer>
      </Modal>
    );
  }
  if (view.kind === "ask") {
    const doubt = view.verdict.level === "suspect";
    return (
      <Modal title="Vérification du dépôt" className="wide" onClose={() => {}}>
        <h2>{doubt ? `${view.name} montre des signes suspects` : `${view.name} n'a pas pu être vérifié`}</h2>
        {doubt && <p>Ce sont des indices, pas une preuve : un projet honnête peut aussi en montrer.</p>}
        <Reasons v={view.verdict} />
        <footer className="wrap">
          <button className="quiet" onClick={() => decide("keep")}>Garder quand même</button>
          {!view.verdict.deep && <button className="btn" onClick={() => decide("deep")}>L'essayer dans la machine isolée</button>}
          <button className="btn go" autoFocus onClick={() => decide("drop")}>Ne pas le garder</button>
        </footer>
      </Modal>
    );
  }
  if (view.kind === "refused") {
    return (
      <Modal title="Dépôt dangereux" onClose={forget}>
        <h2 className="bad">{view.name} est dangereux</h2>
        <p>HoneyClone a la preuve d'un comportement malveillant. Le dépôt a été effacé, et rien n'a été exécuté sur ta machine.</p>
        <Reasons v={view.verdict} />
        <footer><button className="btn go" autoFocus onClick={forget}>Compris</button></footer>
      </Modal>
    );
  }
  if (view.kind === "failed") {
    return (
      <Modal title="Clonage arrêté" onClose={forget}>
        <h2>{view.name} n'a pas été cloné</h2>
        <p>{view.message}</p>
        <footer><button className="btn go" autoFocus onClick={forget}>Fermer</button></footer>
      </Modal>
    );
  }
  const { project } = view;
  return (
    <Modal title="Dépôt cloné" onClose={forget}>
      <h2>{view.name} est prêt</h2>
      <p>{view.verdict.level === "clean" ? "HoneyClone n'a rien trouvé de suspect. Ce n'est jamais une garantie totale." : view.verdict.level === "skipped" ? "Il n'a pas été vérifié, comme tu l'as choisi : lis ses commandes avant de le lancer." : "Tu l'as gardé malgré le doute : lis ses commandes avant de le lancer."}</p>
      <p className="path">{view.dir}</p>
      {!project && <p className="hint">Sans package.json ni fichier Docker Compose, il ne rejoint pas la liste des projets.</p>}
      <footer><button className={project ? "btn" : "btn go"} onClick={forget}>Fermer</button>{project && <button className="btn go" autoFocus onClick={() => { forget(); actions.select(project, "commands"); }}>Voir le projet</button>}</footer>
    </Modal>
  );
}
