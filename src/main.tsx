import "@fontsource/hanken-grotesk/latin-400.css";
import "@fontsource/hanken-grotesk/latin-500.css";
import "@fontsource/hanken-grotesk/latin-600.css";
import "@fontsource/hanken-grotesk/latin-700.css";
import "@fontsource/cascadia-mono/latin-400.css";
import "@fontsource/cascadia-mono/latin-700.css";
import "@fontsource/cascadia-mono/latin-ext-400.css";
import "@fontsource/cascadia-mono/extra-400.css";
import "@fontsource/cascadia-mono/symbols2-400.css";
import "@fontsource/cascadia-mono/braille-400.css";
import "./styles.css";
import { createRoot } from "react-dom/client";
import { App } from "./App";

// Le terminal mesure sa police à la création : elle doit déjà être là.
Promise.allSettled(["400", "700"].map((w) => document.fonts.load(`${w} 14px "Cascadia Mono"`, "a─▐")))
  .then(() => createRoot(document.getElementById("root")!).render(<App />));
