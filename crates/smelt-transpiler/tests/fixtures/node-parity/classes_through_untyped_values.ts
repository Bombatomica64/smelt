/** A class that a value without a type holds, seen through an interface: the class itself. */
interface Named { v: number; make?(n: number): string }
class Pet { static v = 1; static make(n: number): string { return "p" + n + Pet.v; } static self(): Named { return this; } }
const a: any = Pet; const n: Named = a; n.v = 2; console.log(Pet.v, typeof n, n.make!(1), n === (Pet as Named));
const s = Pet.self(); s.v = 3; console.log(Pet.v, s === n);
const u: unknown = Pet; const m = u as Named; m.v = 4; console.log(Pet.v, n.v, m.v);
function pick(c: boolean): Named { return c ? { v: 9 } : Pet; } const p = pick(false); p.v = 5; console.log(Pet.v, typeof p, typeof pick(true), pick(true).v);
const list: any[] = [Pet, { v: 7 }]; for (const x of list as Named[]) { x.v++; console.log(typeof x, x.v); } console.log(Pet.v);
const made: Record<string, any> = { Pet }; const q: Named = made["Pet"]; q.v = 10; console.log(Pet.v, a.v);
interface Counted { count: number; label?: string }
class Jar { static count = 1; static #open = 0; static opened(): number { return Jar.#open; } label = "jar"; count = 5; }
class Lid extends Jar { static size = 2; }
function counted(value: unknown): Counted { return value as Counted; }
const jar = counted(Jar), one = counted(new Jar()), lid = counted(Lid);
jar.count += 1; one.count += 1; lid.count = 9; console.log(Jar.count, one.count, one.label, jar.label, Lid.count, jar === (Jar as Counted), jar === lid);
interface Plain { v: number } interface Tagged { v: number; tag?: string }
class Even { static v = 1; size = 2; } class Odd { static v = 1; static tag = 5; }
const held: any = [Even, Odd], even: Plain = held[0], tagged: Tagged = even, odd: Plain = held[1], other: Tagged = odd;
tagged.v = 4; tagged.tag = "x"; console.log(Even.v, even.v, tagged.tag, held[0].tag, typeof tagged, odd.v, other.v);
const instance: any = new Even(), its: Tagged = instance.constructor; its.v = 6; console.log(Even.v, its.tag, its === tagged);
interface Inner { n: number } interface Outer { v: number; inner?: Inner }
class Keeper { static v = 1; } const kept: any = Keeper, outer: Outer = kept, inner: Inner = { n: 1 };
outer.inner = inner; outer.inner.n = 5; console.log(inner.n, outer.inner === inner, kept.inner.n);
interface Marked { v: number; mark?: string } class Loose { static v = 1; }
const loose: any = Loose, marked: Marked = loose; marked.mark = "x"; delete marked.mark; console.log("mark" in loose, "mark" in Loose, marked.mark);
export {};
