import { memo } from "react";

const BOXES = ["#c4492f", "#e0a63a", "#2c6f8a", "#2f8468", "#a83a2c"];

function Crane({ x, y, scale, color }: { x: number; y: number; scale: number; color: string }) {
  return (
    <g transform={`translate(${x} ${y}) scale(${scale})`} fill="none" stroke={color} strokeWidth="7">
      <path d="M0 0V-190M80 0V-190M-14 -190H94M0 -95H80M0 -95L80 -190M22 -190V-262L-190 -196M22 -262L190 -200M-200 -192H200" />
      <path d="M-120 -192V-120" strokeWidth="3" /><path d="M-146 -120h52v22h-52z" fill={color} />
    </g>
  );
}

/** Le décor : un port au crépuscule. Dessiné une fois, immobile, derrière toute l'interface. */
export const Scene = memo(function Scene() {
  const stacks = Array.from({ length: 21 }, (_, i) => Array.from({ length: 1 + ((i * 7) % 4) }, (_, j) => [i, j] as const)).flat();
  return (
    <div className="scene" aria-hidden="true">
      <svg viewBox="0 0 1180 730" preserveAspectRatio="xMidYMax slice">
        <defs>
          <linearGradient id="eau" x2="0" y2="1"><stop stopColor="#5d9a87" /><stop offset="1" stopColor="#0d3a31" /></linearGradient>
        </defs>
        <circle cx="330" cy="512" r="44" fill="#ffe1b0" />
        <path d="M0 580V540l150-28 170 30 190-38 240 34 200-26 230 30v38z" fill="#3b7a6c" />
        <Crane x={640} y={570} scale={1} color="#1d5a4e" />
        <Crane x={900} y={575} scale={1.35} color="#103f36" />
        <Crane x={180} y={575} scale={0.8} color="#2a6a5c" />
        {stacks.map(([i, j]) => (
          <g key={`${i}-${j}`}>
            <path d={`M${520 + i * 33} ${560 - j * 18}h31v16h-31z`} fill={BOXES[(i * 3 + j * 2) % 5]} />
            <path d={`M${520 + i * 33} ${571 - j * 18}h31v5h-31z`} fill="#0b2a24" opacity=".35" />
          </g>
        ))}
        <path d="M0 577h1180v153H0z" fill="url(#eau)" />
        {Array.from({ length: 34 }, (_, i) => (
          <path key={i} d={`M${(i * 137) % 1180} ${600 + ((i * 29) % 125)}h${40 + ((i * 31) % 90)}`} stroke={i % 3 ? "#7fb5a4" : "#f7c79b"} strokeWidth="2" opacity=".45" />
        ))}
        <path d="M40 585h330l-34 40H74z" fill="#0c2f28" />
        <path d="M96 585v-34h40v34M150 567h170v18H150z" fill="#c4492f" />
        <path d="M96 551h40v34H96z" fill="#eaf0ea" />
      </svg>
    </div>
  );
});
