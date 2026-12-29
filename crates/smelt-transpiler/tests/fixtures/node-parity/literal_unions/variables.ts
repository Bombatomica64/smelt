// Locals, a module variable, a captured variable and the results of functions.
type Gear = "fast" | "slow" | "off";
type AnyGear = Gear | "other one";
let current: Gear = "fast";
function next(mode: Gear): Gear {
  switch (mode) {
    case "fast": return "slow";
    case "slow": return "off";
    default: return "fast";
  }
}
function widen(mode: Gear): AnyGear { return mode; }
function parse(text: string): Gear | undefined {
  if (text === "fast" || text === "slow") return text;
  return undefined;
}
function speed(mode: Gear): number {
  if (mode === "off") return 0;
  return mode === "fast" ? 10 : 1;
}
function label(mode: Gear): string { return `<${mode}:${mode.length}>` + mode.toUpperCase(); }
export function run(): void {
  let mode: Gear = "off";
  let total = 0;
  for (let i = 0; i < 7; i++) {
    mode = next(mode);
    total += speed(mode);
    current = mode;
  }
  console.log(mode, total, current, label(mode), widen(mode));
  const parsed = parse("slow");
  console.log(parsed, parse("x"), parsed === mode, typeof parsed, JSON.stringify({ m: mode, l: [mode] }));
  if (parsed) console.log(speed(parsed));
  const seen: unknown = mode;
  console.log(seen === "slow", [mode], { mode });
  const change = (): void => { mode = "off"; };
  change();
  console.log(mode, mode < "p", mode + 1);
  const w: AnyGear = widen(mode);
  console.log(w === mode, w !== "other one");
}
