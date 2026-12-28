import { useEffect, useState } from "react";
import { api, type Owner, type PortRow, type Project, type Review } from "../ipc/client";
import { Modal } from "../ui";

export function ownerText(o: Owner, process: string): string {
  switch (o.kind) {
    case "project": return `Projet ${o.name}`;
    case "container": return `Conteneur ${o.name}`;
    case "service": return `Service ${o.label}`;
    case "docker": return "Moteur Docker";
    case "wsl": return "WSL";
    case "system": return "Windows";
    case "app": return process;
  }
}

export const canFree = (o: Owner) => !["system", "docker", "wsl"].includes(o.kind);

function consequence(r: PortRow): string {
  switch (r.owner.kind) {
    case "project": return `Le projet ${r.owner.name} sera arrêté.`;
    case "container": return `Le conteneur ${r.owner.name} sera arrêté. Ses données sont conservées.`;
    case "service": return `Le service ${r.owner.label} sera arrêté. Windows demandera ton autorisation.`;
    case "app": return `Le programme ${r.process} sera arrêté net : un travail non enregistré serait perdu.`;
    default: return "Portique ne touche pas à ce programme : l'arrêter toucherait Windows ou tout Docker.";
  }
}

export function ReviewDialog({ project, onClose, onApproved }: { project: Project; onClose: () => void; onApproved: () => void }) {
  const [review, setReview] = useState<Review | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = () => api.review(project.id).then(setReview, (e) => setError(String(e)));
  useEffect(() => { load(); }, [project.id]);
  const accept = async () => {
    try {
      await api.approve(project.id, review!.fingerprint);
      onApproved();
    } catch (e) {
      setError(String(e));
      load();
    }
  };
  return (
    <Modal title="Commandes à approuver" onClose={onClose} className="wide">
      <h2>Ce que {project.name} va exécuter</h2>
      <p>Ces commandes viennent du dossier du projet et auront les mêmes droits que toi. Portique te les remontrera si elles changent.</p>
      <ol className="steps">
        {review?.steps.map((s) => <li key={s.title}><strong>{s.title}</strong><pre>{s.body}</pre></li>)}
      </ol>
      {error && <p className="bad">{error}</p>}
      <footer>
        <button className="btn" onClick={onClose}>Annuler</button>
        <button className="btn go" disabled={!review} onClick={accept}>Approuver et lancer</button>
      </footer>
    </Modal>
  );
}

export function ConflictDialog({ project, row, onClose, onSettings, onFree, onRetry }: {
  project: Project; row?: PortRow; onClose: () => void; onSettings: () => void; onFree: (r: PortRow) => void; onRetry: () => void;
}) {
  if (!row) {
    return (
      <Modal title="Port libéré" onClose={onClose}>
        <h2>Le port {project.expectedPort} est de nouveau libre</h2>
        <footer><button className="btn" onClick={onClose}>Annuler</button><button className="btn go" autoFocus onClick={onRetry}>Lancer {project.name}</button></footer>
      </Modal>
    );
  }
  return (
    <Modal title="Port occupé" onClose={onClose}>
      <h2>{project.name} a besoin du port {row.port}</h2>
      <p>Il est pris par : <strong>{ownerText(row.owner, row.process)}</strong>.</p>
      {row.path && <p className="path">{row.path}</p>}
      <p>{consequence(row)}</p>
      <footer>
        <button className="btn" onClick={onSettings}>Changer de port</button>
        {canFree(row.owner) && <button className="btn go" autoFocus onClick={() => onFree(row)}>Libérer et lancer</button>}
      </footer>
    </Modal>
  );
}

export function FreeDialog({ row, onClose, onFree }: { row: PortRow; onClose: () => void; onFree: () => void }) {
  return (
    <Modal title="Libérer un port" onClose={onClose}>
      <h2>Libérer le port {row.port} ?</h2>
      <p>{consequence(row)}</p>
      {row.path && <p className="path">{row.path}</p>}
      <footer>
        <button className="btn" onClick={onClose}>Annuler</button>
        <button className="btn stop" autoFocus onClick={onFree}>Libérer</button>
      </footer>
    </Modal>
  );
}
