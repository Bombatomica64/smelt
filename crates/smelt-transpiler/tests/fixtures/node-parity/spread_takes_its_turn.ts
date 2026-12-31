// A literal with a spread is evaluated among the other operands, in source order.
export {};
const log: string[] = [];
interface Turn { n: number; s: string; q?: number }
let turn: Turn = { n: 0, s: "r" };
const say = (text: string): number => { log.push(text); return log.length; };
const rebind = (): number => { turn = { n: 9, s: turn.s + "x" }; return say("rebind"); };
const store = (): number => { turn.s += "!"; turn.q = (turn.q ?? 0) + 1; return 7; };
function pair(x: number, o: Turn): string { return x + JSON.stringify(o); }
log.length = 0;
console.log(pair(rebind(), { ...turn, n: 2 }), pair(store(), { ...turn, n: 2 }));
console.log(pair(say("a"), { ...turn, n: say("b") }) + pair(say("c"), { ...turn, s: "l", n: say("d") }), log.join());
// a getter of a class is its prototype's, and a rest pattern's copy is its own
interface Sized { n: number; unit: string }
class Shown { n = 1; get unit(): string { say("proto"); return "s"; } }
const shown: Sized = new Shown(); log.length = 0;
const own = (v: Sized): Sized => ({ ...v, unit: "own" });
console.log(own(shown).n, log.join());
function without(data: unknown, key: string): unknown {
  const { [key]: gone, ...rest } = data as Record<string, unknown>;
  return { ...rest, [key]: say("call") };
}
console.log(JSON.stringify(without({ a: 1, get c() { return say("getter"); } }, "a")), log.join());
