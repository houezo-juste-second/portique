import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { Terminal as Xterm, type ITheme } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { useEffect, useRef } from "react";
import { api } from "../ipc/client";
import { linkMenu } from "./Links";

/** Le fond est transparent : on voit le voile du panneau, puis le port. Ce vert ne sert qu'à calculer le contraste du texte. */
const THEME: ITheme = {
  background: "rgba(44, 58, 48, 0)", foreground: "#e6f1eb", cursor: "#ffc933", cursorAccent: "#10201b", selectionBackground: "rgba(127, 224, 166, .35)",
  black: "#10201b", red: "#ff9c86", green: "#7fe0a6", yellow: "#ffc933", blue: "#9cc9ff", magenta: "#e6b0e0", cyan: "#86dbe0", white: "#d5e3dc",
  brightBlack: "#a3c0b5", brightRed: "#ffb3a1", brightGreen: "#a2edc0", brightYellow: "#ffdc7a", brightBlue: "#bddbff", brightMagenta: "#f2cbee", brightCyan: "#aeeaee", brightWhite: "#ffffff",
  scrollbarSliderBackground: "rgba(255, 255, 255, .18)", scrollbarSliderHoverBackground: "rgba(255, 255, 255, .3)", scrollbarSliderActiveBackground: "rgba(255, 255, 255, .4)",
};

interface Screen { term: Xterm; fit: FitAddon; el: HTMLDivElement }
/** Gardés hors de React : changer de vue ne doit rien effacer. */
const screens = new Map<number, Screen>();
/** Taille du dernier terminal affiché, pour que Claude démarre déjà à la bonne largeur. */
export const lastSize = { cols: 100, rows: 30 };

/** Après le relâchement de la souris : sinon il compte comme un clic à côté du menu, qui se referme aussitôt. */
const link = (e: MouseEvent, url: string) => { setTimeout(() => linkMenu(url, e.clientX, e.clientY + 8)); };

function copy(term: Xterm) {
  navigator.clipboard.writeText(term.getSelection()).catch(() => {});
  term.clearSelection();
}

/** Souris comme dans PowerShell : glisser sélectionne, clic droit copie ou colle. Un simple clic revient à Claude. */
function mouse(term: Xterm, el: HTMLElement) {
  // Claude peut capter la souris, et la sélection ne serait plus copiable. xterm la garde pour lui avec Maj :
  // on fait comme si la touche était enfoncée. La molette reste à Claude, ainsi que Alt + clic.
  let passing = false;
  let forget = () => {};
  el.addEventListener("mousedown", (e) => {
    if (passing || e.button !== 0 || e.shiftKey || e.altKey || e.ctrlKey || term.modes.mouseTrackingMode === "none") return;
    e.stopImmediatePropagation();
    e.preventDefault();
    const { clientX, clientY, screenX, screenY, detail, buttons } = e;
    e.target!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true, view: window, shiftKey: true, button: 0, buttons, clientX, clientY, screenX, screenY, detail }));
    term.focus();
    forget();
    // Relâché sans avoir glissé : c'était un clic, on le rend à Claude, qui y place son curseur. Un lien garde son menu.
    if (detail !== 1 || el.querySelector(".xterm-cursor-pointer")) return;
    const target = e.target!;
    const up = (u: MouseEvent) => {
      if (u.button !== 0) return;
      forget();
      if (Math.hypot(u.clientX - clientX, u.clientY - clientY) > 4) return;
      setTimeout(() => {
        if (term.hasSelection() || term.modes.mouseTrackingMode === "none") return;
        passing = true;
        for (const type of ["mousedown", "mouseup"]) target.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, view: window, button: 0, clientX, clientY, screenX, screenY, detail: 1 }));
        passing = false;
      });
    };
    forget = () => document.removeEventListener("mouseup", up, true);
    document.addEventListener("mouseup", up, true);
  }, true);
  for (const type of ["mousedown", "mouseup"] as const) el.addEventListener(type, (e) => { if (e.button === 2) e.stopImmediatePropagation(); }, true);
  el.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    e.stopImmediatePropagation();
    if (term.hasSelection()) copy(term);
    else navigator.clipboard.readText().then((t) => { if (t) term.paste(t); }, () => {});
    term.focus();
  }, true);
  // Copie demandée par Claude lui-même. Il peut écrire dans le presse-papiers, jamais le lire.
  term.parser.registerOscHandler(52, (data) => {
    const text = data.slice(data.indexOf(";") + 1);
    if (text && text !== "?" && text.length < 1_400_000) {
      try { navigator.clipboard.writeText(new TextDecoder().decode(Uint8Array.from(atob(text), (c) => c.charCodeAt(0)))).catch(() => {}); } catch { /* texte mal codé */ }
    }
    return true;
  });
}

function create(id: number, size: number, onError: (e: string) => void): Screen {
  const term = new Xterm({
    theme: THEME, allowTransparency: true, fontFamily: '"Cascadia Mono", Consolas, monospace', fontWeightBold: 700, fontSize: size, lineHeight: 1.15, scrollback: 5000,
    cursorBlink: true, minimumContrastRatio: 4.5, windowsPty: { backend: "conpty", buildNumber: 22000 },
    // Le texte d'un lien peut cacher une autre adresse : le menu montre la vraie avant d'ouvrir.
    linkHandler: { activate: link, allowNonHttpProtocols: false },
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.loadAddon(new WebLinksAddon(link));
  const send = (data: string) => { api.write(id, data).catch(() => { /* session terminée : l'onglet le dit déjà */ }); };
  term.onData(send);
  term.attachCustomKeyEventHandler((e) => {
    const key = e.key.toLowerCase();
    if (e.shiftKey && key === "enter" && !e.ctrlKey && !e.altKey) {
      // Retour à la ligne dans Claude, au lieu d'envoyer.
      if (e.type === "keydown") send("\u001b\r");
      e.preventDefault();
      return false;
    }
    if (!e.ctrlKey || e.altKey) return true;
    if (key === "c" && term.hasSelection()) {
      if (e.type === "keydown") copy(term);
      e.preventDefault();
      return false;
    }
    // Collage par le navigateur, recherche et changement de vue par Portique.
    return !(key === "v" || key === "k" || /^[1-9]$/.test(key));
  });
  const el = document.createElement("div");
  el.className = "xterm-host";
  mouse(term, el);
  const s = { term, fit, el };
  screens.set(id, s);
  api.attach(id, (b) => term.write(b)).catch((e) => onError(String(e)));
  return s;
}

export function dropScreen(id: number) {
  screens.get(id)?.term.dispose();
  screens.delete(id);
}

/** Colle un texte sans l'envoyer : l'utilisateur relit, puis appuie sur Entrée. */
export function pasteInto(id: number, text: string) {
  const t = screens.get(id)?.term;
  // Aucun caractère de commande ne passe : une sortie de programme ne doit pas piloter le terminal.
  // eslint-disable-next-line no-control-regex
  t?.paste(text.replace(/\u001b\[[0-9;?]*[A-Za-z]/g, "").replace(/[\u0000-\u0008\u000b-\u001f\u007f-\u009f]/g, ""));
  t?.focus();
}

export function TerminalPane({ id, size, onError }: { id: number; size: number; onError: (e: string) => void }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const s = screens.get(id) ?? create(id, size, onError);
    box.current!.append(s.el);
    if (!s.term.element) s.term.open(s.el);
    if (s.term.options.fontSize !== size) s.term.options.fontSize = size;
    let timer = 0;
    const fit = () => {
      const d = s.fit.proposeDimensions();
      if (!d || !Number.isFinite(d.cols) || d.cols < 20 || d.rows < 5) return;
      if (d.cols === s.term.cols && d.rows === s.term.rows && lastSize.cols === d.cols && lastSize.rows === d.rows && s.el.dataset.sized) return;
      s.el.dataset.sized = "1";
      s.fit.fit();
      Object.assign(lastSize, d);
      api.resize(id, d.cols, d.rows).catch(() => {});
    };
    fit();
    s.term.focus();
    // Pendant qu'on étire la fenêtre, Claude ne redessine qu'à la fin.
    const o = new ResizeObserver(() => { clearTimeout(timer); timer = window.setTimeout(fit, 80); });
    o.observe(box.current!);
    return () => { clearTimeout(timer); o.disconnect(); s.el.remove(); };
  }, [id, size]);
  return <div ref={box} className="console" />;
}
