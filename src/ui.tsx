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

const PATHS = {
  projects: "M4 6h16M4 12h16M4 18h10",
  claude: "M4 5h16v11H9l-5 4zM8 9l2 2-2 2M12 13h4",
  ports: "M12 6v15M5 14c0 4 3 7 7 7s7-3 7-7M8 9h8M12 2a2 2 0 1 0 .1 0",
  services: "M4 5h16v5H4zM4 14h16v5H4zM8 7.5h.1M8 16.5h.1",
  docker: "M3 12h18c0 5-4 8-9 8s-9-3-9-8zM6 12V8h4v4M10 12V8h4v4M10 8V4h4v4",
  packages: "M4 8l8-4 8 4v8l-8 4-8-4zM4 8l8 4 8-4M12 12v8",
  forges: "M7 8v8M7 4a2 2 0 1 0 .1 0M7 16a2 2 0 1 0 .1 0M17 5a2 2 0 1 0 .1 0M17 9c0 4-4 4-10 4",
  journal: "M6 3h12v18H6zM9 8h6M9 12h6M9 16h3",
  look: "M4 7h9M17 7h3M15 5a2 2 0 1 0 .1 0M4 17h3M11 17h9M9 15a2 2 0 1 0 .1 0",
};
export function Icon({ name }: { name: keyof typeof PATHS }) {
  return <svg className="icon" viewBox="0 0 24 24" aria-hidden="true"><path d={PATHS[name]} /></svg>;
}
