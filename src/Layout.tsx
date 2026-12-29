import { useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import { Icon } from "./ui";

const read = (key: string) => { try { return Number(localStorage.getItem(key)) || null; } catch { return null; } };

/** Une taille choisie par l'utilisateur et retenue. Nulle tant qu'il n'a rien réglé : la charte décide. */
export function useSize(key: string) {
  const [size, setSize] = useState<number | null>(() => read(key));
  return [size, (v: number | null) => { setSize(v); if (v) localStorage.setItem(key, String(v)); else localStorage.removeItem(key); }] as const;
}

/** Séparation à faire glisser, ou à déplacer avec les flèches. Un double-clic remet la taille d'origine.
 *  `side` dit quel voisin on mesure : celui d'avant (la liste) ou celui d'après (la sortie). */
export function Splitter({ label, axis, side, min, keep, onSize }: { label: string; axis: "x" | "y"; side: "before" | "after"; min: number; keep: number; onSize: (v: number | null) => void }) {
  const bar = useRef<HTMLDivElement>(null);
  const grab = useRef<{ at: number; size: number } | null>(null);
  const measure = () => {
    const el = (side === "before" ? bar.current!.previousElementSibling : bar.current!.nextElementSibling)!.getBoundingClientRect();
    return axis === "x" ? el.width : el.height;
  };
  const set = (v: number) => {
    const all = bar.current!.parentElement!.getBoundingClientRect();
    onSize(Math.round(Math.max(min, Math.min(v, (axis === "x" ? all.width : all.height) - keep))));
  };
  const at = (e: PointerEvent) => (axis === "x" ? e.clientX : e.clientY);
  const way = side === "before" ? 1 : -1;
  const key = (e: KeyboardEvent) => {
    const d = { [axis === "x" ? "ArrowRight" : "ArrowDown"]: 24, [axis === "x" ? "ArrowLeft" : "ArrowUp"]: -24 }[e.key];
    if (d) { e.preventDefault(); set(measure() + d * way); }
  };
  return (
    <div ref={bar} className="splitter" data-axis={axis} role="separator" aria-label={label} aria-orientation={axis === "x" ? "vertical" : "horizontal"} tabIndex={0}
      title={`${label} : fais glisser. Double-clic pour la taille d'origine.`}
      onPointerDown={(e) => { if (e.button) return; e.preventDefault(); e.currentTarget.setPointerCapture(e.pointerId); grab.current = { at: at(e), size: measure() }; }}
      onPointerMove={(e) => { if (grab.current) set(grab.current.size + (at(e) - grab.current.at) * way); }}
      onLostPointerCapture={() => { grab.current = null; }}
      onDoubleClick={() => onSize(null)} onKeyDown={key} />
  );
}

/** Une liste et son panneau, dont l'utilisateur règle le partage. */
export function Split({ list, children }: { list: ReactNode; children: ReactNode }) {
  const [width, setWidth] = useSize("largeur-liste");
  return (
    <div className="split" data-list={list ? true : undefined} style={width ? { "--liste": `${width}px` } as CSSProperties : undefined}>
      {list}
      {list && <Splitter label="Largeur de la liste" axis="x" side="before" min={230} keep={340} onSize={setWidth} />}
      {children}
    </div>
  );
}

export interface Item { label: string; hint?: string; disabled?: boolean; go: () => void }

/** Actions secondaires, rangées derrière trois points. */
export function More({ label, items }: { label: string; items: Item[] }) {
  const button = useRef<HTMLButtonElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  if (!items.length) return null;
  const place = () => {
    const b = box.current!, r = button.current!.getBoundingClientRect();
    b.style.left = `${Math.max(8, r.right - b.offsetWidth)}px`;
    b.style.top = `${Math.max(8, Math.min(r.bottom + 6, innerHeight - b.offsetHeight - 8))}px`;
  };
  return (
    <>
      <button ref={button} className="quiet more-button" aria-label={label} title={label} aria-haspopup="menu" aria-expanded={open} onClick={() => { box.current!.togglePopover(); if (box.current!.matches(":popover-open")) place(); }}><Icon name="more" /></button>
      <div ref={box} popover="auto" className="link-menu" role="menu" aria-label={label} onToggle={(e) => setOpen(e.newState === "open")}>
        {items.map((i) => (
          <button key={i.label} role="menuitem" disabled={i.disabled} onClick={() => { box.current!.hidePopover(); i.go(); }}><span>{i.label}{i.hint && <small>{i.hint}</small>}</span></button>
        ))}
      </div>
    </>
  );
}
