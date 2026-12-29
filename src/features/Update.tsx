import { useCallback, useEffect, useState } from "react";
import { api, type Release } from "../ipc/client";
import { Modal } from "../ui";

/** Cherche au démarrage, puis deux fois par jour. Sans réponse de GitHub, on n'en parle pas. */
export function useUpdate() {
  const [found, setFound] = useState<Release | null>(null);
  const check = useCallback(async () => { const r = await api.updateCheck(); setFound(r); return r; }, []);
  useEffect(() => {
    const quiet = () => { check().catch(() => {}); };
    const first = setTimeout(quiet, 4000);
    const t = setInterval(quiet, 12 * 3600e3);
    return () => { clearTimeout(first); clearInterval(t); };
  }, [check]);
  return { found, check };
}

export function UpdateDialog({ release, busy, onClose }: { release: Release; busy: string[]; onClose: () => void }) {
  const [at, setAt] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const go = async () => {
    setError(null);
    setAt(0);
    try { await api.updateInstall(setAt); } catch (e) { setError(String(e)); setAt(null); }
  };
  return (
    <Modal title="Mise à jour" onClose={at == null ? onClose : () => {}}>
      <h2>Portique {release.version} est disponible</h2>
      {release.notes && <p className="notes">{release.notes}</p>}
      {at == null
        ? <p className="hint">Portique va se fermer, s'installer, puis se rouvrir. Windows te demandera ton accord.{busy.length > 0 && ` Seront arrêtés : ${busy.join(", ")}.`}</p>
        : <div className="field" role="status">{at < 100 ? `Téléchargement, ${at} %` : "Installation…"}<progress max={100} value={at} aria-label="Téléchargement" /></div>}
      {error && <p className="bad" role="alert">{error}</p>}
      <footer><button className="btn" disabled={at != null} onClick={onClose}>Plus tard</button><button className="btn go" disabled={at != null} onClick={go}>Mettre à jour</button></footer>
    </Modal>
  );
}
