// An interface value whose properties are getters keeps them when it becomes untyped:
// each read runs one, making the untyped value runs none, and a setter still runs.
interface Gauge { value: number; label?: string; note: string | null }
interface Dial { level: number }
interface Read { read: () => number }
let runs = 0;
let n = 0;
const make = (): Gauge => ({ get value() { runs++; return ++n; }, get label() { runs++; return n > 2 ? "high" : undefined; }, get note() { runs++; return null; } });
const g = make();
const u: unknown = g;
console.log("erased", runs);
const o = u as { value: number; label?: string; note: string | null };
console.log(o.value, o.value, runs);
const back = u as Gauge;
console.log(back.value, back.value, g.value, runs);
console.log(Object.keys(u as object).join(), runs);
console.log(JSON.stringify(u), runs);
const any: any = make();
console.log(any.value + any.value, any.label || "none", any.note, runs);
const spread = { ...(any as object) } as Gauge;
console.log(spread.value, spread.value, runs);
let level = 1;
const dial: Dial = { get level() { runs++; return level; }, set level(next: number) { runs++; level = next * 2; } };
const loose: any = dial;
loose.level = 5;
console.log(level, loose.level, dial.level, runs);
const again = loose as Dial;
again.level = 7;
console.log(level, again.level, runs);
const reader: Read = { get read() { runs++; const at = runs; return () => at; } };
const anyReader: any = reader;
console.log(anyReader.read() < anyReader.read(), runs);
const readBack = anyReader as Read;
console.log(readBack.read() < readBack.read(), runs);
const list: unknown[] = [make(), dial];
console.log((list[0] as any).value, (list[1] as any).level, runs);
const bound = <T extends Gauge>(value: T): number => value.value || 100;
console.log(bound(make()), runs);
console.log(u, dial);
console.log(structuredClone(any).note, runs);
export {};
