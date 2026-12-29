// A union given to a larger one, to a smaller one after a test, and to one that shares some texts.
type Mode = "fast" | "slow";
type Wider = Mode | "off";
type Other = "fast" | "off" | "on";
function narrow(w: Wider): Mode { if (w === "fast" || w === "slow") return w; return "fast"; }
function cross(w: Wider): Other { if (w === "fast") return w; if (w !== "slow") return w; return "on"; }
function choose(n: number): Mode { return n > 1 ? "fast" : "slow"; }
function both(n: number): string { const w: Wider = n > 0 ? choose(n) : "off"; return w; }
function deep(n: number): Mode | null { return n > 2 ? "fast" : n > 1 ? "slow" : null; }
function sw(w: Wider): Mode { switch (w) { case "off": return "slow"; default: return w; } }
let g: Mode | null = null;
let h: Mode = "fast";
function set(n: number): void { g = n > 1 ? "fast" : null; h = g ?? h; const k = (h = "slow"); console.log(k, g, h); }
export function run(): void {
  for (const w of ["fast", "slow", "off"] as Wider[]) console.log(narrow(w), cross(w), sw(w));
  console.log(choose(1), choose(2), both(0), both(1), both(2), deep(1), deep(2), deep(3));
  set(1); set(2); if (g) console.log(g); if (!h) console.log("no"); else console.log(h);
  const picked = choose(3); const again = picked; console.log(again === "fast", again);
}
