import { useEffect, useRef, useState, type ReactNode } from "react";

/** Fenêtre modale native : focus piégé et touche Échap gérés par le navigateur. */
export function Modal({ title, onClose, children, className = "" }: { title: string; onClose: () => void; children: ReactNode; className?: string }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = ref.current!;
    if (!d.open) d.showModal();
  }, []);
  return (
    <dialog ref={ref} className={`modal ${className}`} aria-label={title} onCancel={(e) => { e.preventDefault(); onClose(); }}
      onMouseDown={(e) => { if (e.target === ref.current) onClose(); }}>
      {children}
    </dialog>
  );
}

export function Confirm({ title, action, onClose, onConfirm, children }: { title: string; action: string; onClose: () => void; onConfirm: () => void; children?: ReactNode }) {
  return (
    <Modal title={title} onClose={onClose}>
      <h2>{title}</h2>
      {children}
      <footer><button className="btn" autoFocus onClick={onClose}>Annuler</button><button className="btn stop" onClick={onConfirm}>{action}</button></footer>
    </Modal>
  );
}

export function LogsModal({ name, load, empty, onClose }: { name: string; load: () => Promise<string[]>; empty: string; onClose: () => void }) {
  const [lines, setLines] = useState<string[] | null>(null);
  useEffect(() => { load().then(setLines, (e) => setLines([String(e)])); }, [name]);
  return (
    <Modal title={`Journaux de ${name}`} onClose={onClose} className="wide">
      <h2>Journaux de {name}</h2>
      <Output lines={lines ?? []} empty={lines ? empty : "Lecture…"} />
      <footer><button className="btn" onClick={onClose}>Fermer</button></footer>
    </Modal>
  );
}

export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return <div className="empty"><h2>{title}</h2>{children}</div>;
}

const COLORS = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];

/** Couleurs de terminal. Tout le reste est du texte, jamais du HTML. */
export function Ansi({ text }: { text: string }) {
  const out: ReactNode[] = [];
  let cls = new Set<string>();
  // eslint-disable-next-line no-control-regex
  text.split(/(\u001b\[[0-9;?]*[A-Za-z])/).forEach((part, i) => {
    if (part.startsWith("\u001b[")) {
      if (!part.endsWith("m")) return;
      const codes = part.slice(2, -1).split(";").map(Number);
      for (let k = 0; k < codes.length; k++) {
        const c = codes[k];
        const color = (n: number) => { cls = new Set([...cls].filter((x) => !x.startsWith("c-"))); if (n >= 0) cls.add(`c-${COLORS[n]}`); };
        if (c === 0) cls = new Set();
        else if (c === 1) cls.add("bold");
        else if (c === 2) cls.add("dim");
        else if (c === 22) { cls.delete("bold"); cls.delete("dim"); }
        else if (c >= 30 && c <= 37) color(c - 30);
        else if (c >= 90 && c <= 97) color(c - 90);
        else if (c === 39) color(-1);
        else if (c === 38 || c === 48) k += codes[k + 1] === 5 ? 2 : 4;
      }
    } else if (part) out.push(<span key={i} className={[...cls].join(" ")}>{part}</span>);
  });
  return <>{out}</>;
}

/** Sortie qui suit la fin du texte, sauf si l'utilisateur est remonté. */
export function Output({ lines, empty }: { lines: string[]; empty: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  useEffect(() => { if (stick.current && ref.current) ref.current.scrollTop = ref.current.scrollHeight; }, [lines]);
  return (
    <div ref={ref} className="output" tabIndex={0} role="log" aria-label="Sortie"
      onScroll={(e) => { const t = e.currentTarget; stick.current = t.scrollHeight - t.scrollTop - t.clientHeight < 24; }}>
      {lines.length ? lines.map((l, i) => <div key={i}>{l ? <Ansi text={l} /> : "\u00a0"}</div>) : <p>{empty}</p>}
    </div>
  );
}
