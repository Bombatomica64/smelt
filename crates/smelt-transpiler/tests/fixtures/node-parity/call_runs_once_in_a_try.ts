// A call whose value is tested and then used runs once, inside a `try` as outside.
let calls = 0;
const count = (value: number): number => { calls++; return value; };
const text = (value: string): string => { calls++; return value; };
class Box {
  constructor(readonly run: () => number) {}
  twice(): number { return count(2); }
}
interface Hooks { run?: () => number; name: () => string }
const show = (label: string, value: unknown): void => { console.log(label, value, calls); calls = 0; };
const callback = (run: () => number): number => { try { return run() || 100; } catch { return -1; } };
const and = (run: () => number): number => { try { return run() && 7; } catch { return -1; } };
const chosen = (run: () => string): string => { try { return run() || "empty"; } catch { return "failed"; } };
const field = (box: Box): number => { try { return box.run() || 100; } catch { return -1; } };
const method = (box: Box): number => { try { return box.twice() || 100; } catch { return -1; } };
const optional = (hooks: Hooks): number => { try { return hooks.run?.() || 100; } catch { return -1; } };
const named = (hooks: Hooks): string => { try { return hooks.name() || "none"; } catch { return "failed"; } };
const nullish = (run: () => number | undefined): number => { try { return run() ?? 100; } catch { return -1; } };
const finished = (run: () => number): number => { let out = 0; try { out = run() || 100; } finally { out += run() || 1; } return out; };
const outside = (run: () => number): number => run() || 100;
for (const value of [0, 5]) {
  const run = (): number => count(value);
  show("callback", callback(run));
  show("and", and(run));
  show("chosen", chosen(() => text(value ? "word" : "")));
  show("field", field(new Box(run)));
  show("method", method(new Box(run)));
  show("optional", optional({ run, name: () => text("") }));
  show("optional missing", optional({ name: () => text("") }));
  show("named", named({ name: () => text(value ? "n" : "") }));
  show("nullish", nullish(() => value ? undefined : count(value)));
  show("finished", finished(run));
  show("outside", outside(run));
}
show("throws", callback(() => { calls++; throw new Error("no"); }));
export {};
