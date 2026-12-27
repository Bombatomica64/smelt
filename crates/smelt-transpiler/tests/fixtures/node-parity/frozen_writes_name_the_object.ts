// A refused change of a frozen, sealed or non-extensible object names the real key and
// the object: its class, `Object` or an array. A setter and a private field are no
// property of the frozen object. A getter's class is the one that declares it.
class Gauge {
  #v = 1;
  plain = 1;
  get level(): number { return this.#v; }
  set level(v: number) { this.#v = v; }
  get only(): number { return 7; }
}
class Low extends Gauge {
  extra = 1;
  get own(): number { return 8; }
}
interface Plain { plain: number }

function attempt(change: () => void): string {
  try {
    change();
    return "ok";
  } catch (e) {
    return (e as Error).name + ": " + (e as Error).message;
  }
}
function write(o: any, k: string, v: unknown): string {
  return attempt(() => { o[k] = v; });
}
function remove(o: any, k: string): string {
  return attempt(() => { delete o[k]; });
}

const cold: any = Object.freeze({ level: 1 });
console.log(write(cold, "level", 2), "|", write(cold, "fresh", 2), "|", remove(cold, "level"), "|", remove(cold, "fresh"));
console.log(write(null, "level", 2), "|", write(5, "level", 2));

const list: any = Object.freeze([1, 2]);
const at: number = 1;
console.log(write(list, "0", 2), "|", attempt(() => { list[at] = 2; }), "|", attempt(() => { list[7] = 2; }), "|", attempt(() => { delete list[at]; }));

const low: any = Object.freeze(new Low());
console.log(write(low, "plain", 2), "|", write(low, "extra", 2), "|", write(low, "fresh", 2), "|", remove(low, "plain"));
console.log(write(low, "level", 5), low.level, "|", write(low, "only", 1), "|", write(low, "own", 1));
console.log(write(new Low(), "only", 1), "|", write(new Low(), "own", 1), "|", write(new Gauge(), "only", 1));

const typed: Gauge = Object.freeze(new Low()) as Gauge;
const seen: Plain = typed;
const record: Plain = Object.freeze({ plain: 2 }) as Plain;
console.log(attempt(() => { typed.plain = 3; }), "|", attempt(() => { typed.level = 6; }), typed.level);
console.log(attempt(() => { seen.plain = 3; }), "|", attempt(() => { record.plain = 3; }), seen.plain, record.plain);

const loose: any = Object.preventExtensions({ a: 1 });
console.log(write(loose, "b", 5), "|", write(loose, "a", 5), loose.a, "b" in loose, "|", remove(loose, "b"));
const key: string = "b";
const counts = Object.preventExtensions({ a: 1 } as Record<string, number>) as Record<string, number>;
console.log(attempt(() => { counts.a = 3; }), "|", attempt(() => { counts.b = 5; }), "|", attempt(() => { counts[key] = 5; }), "|", attempt(() => { delete counts[key]; }), counts.a, "b" in counts);
const shut = Object.freeze({ a: 1 } as Record<string, number>) as Record<string, number>;
console.log(attempt(() => { shut["a"] = 3; }), "|", attempt(() => { delete shut.a; }), "|", attempt(() => { delete shut[key]; }), shut.a);
const numbers = Object.freeze([1, 2]) as number[];
console.log(attempt(() => { numbers[at] = 3; }), "|", attempt(() => { numbers[5] = 3; }), "|", attempt(() => { numbers.length = 0; }), numbers.length);
const empty: any = Object.preventExtensions([]);
console.log(attempt(() => { empty.sort(); }), empty.length);

export {};
