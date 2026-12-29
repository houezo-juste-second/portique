/** La houle du décor : des vagues nées à l'horizon qui viennent vers soi et soulèvent le bateau. */
export type Sea = "anime" | "lent" | "fixe";
const SPEED: Record<Sea, number> = { anime: 1, lent: 0.45, fixe: 0 };
/** Un mouvement lent n'en demande pas plus : une image sur trois à 60 Hz. */
const FPS = 20;

const FRAG = `precision highp float;
uniform vec2 R; uniform float T, K; uniform sampler2D B;
const float N = 8.0, H = 0.26, SB = 0.50;
// Profil d'une crête : chaque vague garde sa forme en avançant, et se déforme lentement.
float crest(float x, float id, float t) {
  float a = sin(x * 1.7 + id * 2.4 + t * .20), b = sin(x * 1.9 - id * 1.7 - t * .17), c = sin(x * 5.6 + id * 3.1 + t * .5);
  return a * .50 + (1. - abs(b)) * 1.0 - .45 + c * .07;
}
float line(float s) { return pow(s, 1.75); }
float n1(vec2 p) { return fract(sin(dot(floor(p), vec2(41.3, 289.1))) * 43758.5); }
// Le bateau monte quand une crête arrive sous lui.
void boat(vec2 p, inout vec3 col, inout float al) {
  float bp = fract(T - SB * N), heave = cos(bp * 6.2832), tilt = sin(bp * 6.2832) * .022;
      vec2 c = vec2(.18, H + (line(SB) + .012 - heave * .020) * (1. - H));
      vec2 q = p - c; q.y += q.x * tilt * 3.93; 
      vec2 u = vec2(q.x / .288 + .5, q.y / .307 + .80);
      vec4 b = (u.x > 0. && u.x < 1. && u.y > 0. && u.y < 1.) ? texture2D(B, u) : vec4(0.);
      float water = .80 + .035 * sin(p.x * 60. + K * .9) ;
      float sh = smoothstep(.16, .0, abs(u.x - .5) - .38) * smoothstep(1.25, .8, u.y) * step(water, u.y);
      col = mix(col, vec3(.05, .19, .16), sh * .45);
      b *= smoothstep(water + .03, water, u.y);
      col = mix(col, b.rgb / max(b.a, .001), b.a); al = max(al, b.a);
      float foam = smoothstep(.035, .0, abs(u.y - water)) * smoothstep(.49, .45, abs(u.x - .5));
      col = mix(col, vec3(.90, .97, .93), foam * .55);
}
void main() {
  vec2 p = vec2(gl_FragCoord.x / R.x, 1. - gl_FragCoord.y / R.y);
  float v = (p.y - H) / (1. - H), px = 1.6 / R.y / (1. - H);
  float x = (p.x - .5) * 3.93, sun = (.2797 - .5) * 3.93;
  vec3 col = vec3(.93, .72, .54); float al = smoothstep(-px, px, v);
  col = mix(vec3(.86, .72, .57), vec3(.44, .68, .60), smoothstep(0., .05, v));
  float ph = fract(T), base = floor(T);
  bool drawn = false;
  for (float i = 0.; i < N; i++) {
    float s = (i + ph) / N, id = i - base;
    if (!drawn && s > SB) { drawn = true; boat(p, col, al); }
    float amp = .085 * s * s + .022 * s, l = line(s), s2 = s + 1. / N;
    // Seules les deux ou trois vagues qui peuvent toucher ce point sont calculées.
    if (v < l - 1.13 * amp - px) break;
    if (s2 < 1. && v > line(s2) + 1.03 * (.085 * s2 * s2 + .022 * s2) + px && s > .15) continue;
    float z = .16 + s * 1.05, X = x / z;
    float h = crest(X, id, K), y = l - h * amp;
    float d = v - y, m = smoothstep(0., px, d) * smoothstep(.0, .10, s);
    if (m <= 0.) continue;
    float gap = .16 * s + .02, dx = crest(X + .12, id, K) - h;
    float deep = smoothstep(0., gap, d);
    vec3 far = vec3(.45, .67, .59), mid = vec3(.19, .42, .36), near = vec3(.060, .215, .180);
    vec3 body = s < .5 ? mix(far, mid, s * 2.) : mix(mid, near, s * 2. - 1.);
    // Crête claire où la lumière traverse l'eau, creux sombre.
    vec3 c = mix(body * 1.38 + vec3(.05, .06, .05), body * .72, deep);
    c += vec3(.16, .12, .06) * clamp(dx * 3.2, 0., 1.) * (1. - deep) * (.5 + .5 * s);
    // Rides qui suivent le flanc de la vague.
    float r = sin(X * 9. + d / gap * 9. + id * 5. + K * .5) * sin(X * 4.3 - d / gap * 5. + id);
    c += vec3(.12, .14, .12) * smoothstep(.55, .95, r) * (1. - deep) * .7;
    // Écume : seulement sur le haut des crêtes, plus présente près de nous.
    float top = smoothstep(.25, .95, h), br = .5 + .5 * sin(X * 17. + id * 9. + K * .3) * sin(X * 7.3 - id);
    float w = (.007 + .026 * s * s) * (.35 + br);
    c = mix(c, vec3(.92, .98, .94), (1. - smoothstep(w * .3, w, d)) * (.20 + .70 * top * br));
    // Chemin de lumière du soleil, brisé par les vagues.
    float path = exp(-pow((x - sun) / (.16 + v * .42), 2.));
    float gl = sin(X * 13. + id * 4. + K * .8) * sin(d / gap * 11. - K * .45 + X * 2.);
    c = mix(c, vec3(1., .85, .62), path * (.14 + .80 * smoothstep(.2, .75, gl)) * (1. - deep * .7) * (1. - s * .6));
    col = mix(col, c, m);
  }
  if (!drawn) boat(p, col, al);
  gl_FragColor = vec4(col * al, al);
}`;
export const BOAT = `<svg xmlns="http://www.w3.org/2000/svg" width="680" height="184" viewBox="0 0 340 92"><path d="M2 50h334l-30 42H30z" fill="#0c2f28"/><path d="M2 50h334l-3 5H5z" fill="#d9e8df"/><path d="M50 50V8h44v42z" fill="#eef4ef"/><path d="M56 15h32v7H56z" fill="#1d4a3f"/><path d="M66 8V0h10v8z" fill="#c4492f"/><path d="M108 32h56v18h-56z" fill="#c4492f"/><path d="M166 32h56v18h-56z" fill="#e0a63a"/><path d="M224 32h56v18h-56z" fill="#2c6f8a"/><path d="M137 13h56v18h-56z" fill="#2f8468"/><path d="M195 13h56v18h-56z" fill="#c4492f"/></svg>`;

/** Renvoie null si la carte graphique ne suit pas : le décor dessiné prend alors le relais. */
export function startSea(c: HTMLCanvasElement, onFail: () => void) {
  const gl = c.getContext("webgl", { alpha: true, antialias: false, powerPreference: "low-power" });
  if (!gl) return null;
  let mode: Sea = "fixe", clock = 21, last = 0, timer = 0, frame = 0, ready = false, slow = 0, stopped = false;
  let uR: WebGLUniformLocation | null, uT: WebGLUniformLocation | null, uK: WebGLUniformLocation | null;
  const boat = new Image();

  const setup = () => {
    const g = gl.createProgram();
    for (const [type, code] of [[gl.VERTEX_SHADER, "attribute vec2 a;void main(){gl_Position=vec4(a,0.,1.);}"], [gl.FRAGMENT_SHADER, FRAG]] as const) {
      const s = gl.createShader(type)!;
      gl.shaderSource(s, code);
      gl.compileShader(s);
      gl.attachShader(g, s);
    }
    gl.linkProgram(g);
    if (!gl.getProgramParameter(g, gl.LINK_STATUS)) return !gl.isContextLost() && onFail();
    gl.useProgram(g);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const a = gl.getAttribLocation(g, "a");
    gl.enableVertexAttribArray(a);
    gl.vertexAttribPointer(a, 2, gl.FLOAT, false, 0, 0);
    [uR, uT, uK] = ["R", "T", "K"].map((n) => gl.getUniformLocation(g, n));
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, boat);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    ready = true;
    size();
    plan();
  };
  const draw = () => {
    gl.uniform2f(uR, c.width, c.height);
    gl.uniform1f(uT, clock / 7);
    gl.uniform1f(uK, clock);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };
  const size = () => {
    const w = c.clientWidth, h = c.clientHeight, k = Math.min(1, 1180 / w);
    if (!ready || !w || !h) return;
    c.width = Math.round(w * k);
    c.height = Math.round(h * k);
    gl.viewport(0, 0, c.width, c.height);
    draw();
  };
  // Rien ne tourne quand on regarde ailleurs, ni quand la machine peine : le décor reste alors sur sa dernière image.
  const idle = () => stopped || !ready || !SPEED[mode] || document.hidden || !document.hasFocus() || slow > 20;
  const step = () => {
    timer = 0;
    if (idle()) return;
    frame = requestAnimationFrame((t) => {
      frame = 0;
      if (idle()) return;
      const dt = t - last;
      last = t;
      slow = dt > 110 && dt < 2000 ? slow + 1 : Math.max(0, slow - 1);
      clock += Math.min(100, dt) / 1000 * SPEED[mode];
      draw();
      plan();
    });
  };
  const plan = () => { if (!timer && !frame && !idle()) timer = window.setTimeout(step, 1000 / FPS - 14); };
  const wake = () => {
    slow = 0;
    // Au-delà, les nombres deviennent trop grands pour un calcul précis.
    if (clock > 20000) clock = 21;
    plan();
  };
  const lost = (e: Event) => { e.preventDefault(); ready = false; };

  boat.onload = setup;
  boat.src = `data:image/svg+xml,${encodeURIComponent(BOAT)}`;
  const o = new ResizeObserver(size);
  o.observe(c);
  c.addEventListener("webglcontextlost", lost);
  c.addEventListener("webglcontextrestored", setup);
  addEventListener("focus", wake);
  document.addEventListener("visibilitychange", wake);
  return {
    set(m: Sea) { mode = m; wake(); },
    stop() {
      stopped = true;
      boat.onload = null;
      clearTimeout(timer);
      cancelAnimationFrame(frame);
      o.disconnect();
      c.removeEventListener("webglcontextlost", lost);
      c.removeEventListener("webglcontextrestored", setup);
      removeEventListener("focus", wake);
      document.removeEventListener("visibilitychange", wake);
    },
  };
}
