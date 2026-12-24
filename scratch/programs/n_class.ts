function show(name: string, run: () => string): void {
  let text = "";
  try { text = run(); } catch (error) { text = "throws " + (error instanceof Error ? error.name : "?"); }
  console.log(name + ": " + text);
}
class Box { x = 1; constructor(x: number) { this.x = x; } }
type T = Box;
const v: T = new Box(1);
const say = (r: T | null | undefined): string => r === undefined ? "undefined" : r === null ? "null" : "x" + r.x;
function j1(a?: T, b?: T | null): T | null | undefined { return a ?? b; }
function j2(a: T | null, b?: T | null): T | null | undefined { return a ?? b; }
function j3(a?: T, b: T | null = null): T | null { return a ?? b; }
function j4(a: T | null, b?: T): T | undefined { return a ?? b; }
function j5(a: T | null | undefined, b: T | null | undefined): T | null | undefined { return a ?? b; }
function c1(a?: T, b?: T | null): T { return a ?? b ?? new Box(9); }
function c2(a: T | null, b: T | null | undefined): T { return a ?? b ?? new Box(9); }
function c3(a: T | null | undefined, b?: T, c?: T | null): T { return a ?? b ?? c ?? new Box(9); }
show("j1", () => [say(j1()), say(j1(undefined, null)), say(j1(undefined, v)), say(j1(v, null))].join());
show("j2", () => [say(j2(null)), say(j2(null, null)), say(j2(null, v)), say(j2(v))].join());
show("j3", () => [say(j3()), say(j3(undefined, v)), say(j3(v))].join());
show("j4", () => [say(j4(null)), say(j4(null, v)), say(j4(v))].join());
show("j5", () => [say(j5(null, undefined)), say(j5(undefined, null)), say(j5(null, v)), say(j5(v, null))].join());
show("c1", () => [say(c1()), say(c1(undefined, null)), say(c1(undefined, v))].join());
show("c2", () => [say(c2(null, undefined)), say(c2(null, null)), say(c2(null, v))].join());
show("c3", () => [say(c3(null)), say(c3(undefined, undefined, null)), say(c3(null, undefined, v))].join());
