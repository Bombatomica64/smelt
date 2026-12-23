// `x!` and `x as T` do nothing at run time: an absent `x` used as an object
// throws JavaScript's `TypeError`, whatever the use is.
interface User { name: string; tags: string[]; inner?: Inner; greet: (who: string) => string }
interface Inner { depth: number }
class Box { constructor(public size: number) {} grow(by: number): number { return this.size + by; } }
function report(label: string, run: () => unknown): void {
  try { console.log(label, "value", String(run())); }
  catch (error) { console.log(label, (error as Error).name, (error as Error).message, error instanceof TypeError); }
}
/** Like `report`, for an error Node words by naming the expression or its key. */
function kind(label: string, run: () => unknown): void {
  try { console.log(label, "value", String(run())); }
  catch (error) { console.log(label, (error as Error).name); }
}
function user(there: boolean): User | undefined { return there ? { name: "a", tags: ["t"], greet: (w: string) => "hi " + w } : undefined; }
function userNull(there: boolean): User | null { return there ? { name: "a", tags: ["t"], greet: (w: string) => "hi " + w } : null; }
function box(there: boolean): Box | undefined { return there ? new Box(2) : undefined; }
function text(there: boolean): string | null { return there ? "abc" : null; }
function list(there: boolean): number[] | undefined { return there ? [1, 2] : undefined; }
function both(kind: number): Box | null | undefined { return kind === 0 ? null : kind === 1 ? undefined : new Box(3); }
function table(there: boolean): Map<string, number> | null { return there ? new Map([["k", 1]]) : null; }
for (const there of [true, false]) {
  const u = user(there), n = userNull(there), b = box(there), s = text(there), xs = list(there), m = table(there);
  report("field !", () => u!.name);
  report("field as", () => (u as User).name);
  report("field ! null", () => n!.name);
  report("field as null", () => (n as User).name);
  report("field angle", () => (<User>u).name);
  kind("nested as", () => ((u as unknown) as User).name);
  report("nested !as", () => (u! as User).name);
  report("nested as!", () => (u as User | undefined)!.name);
  report("class field", () => (b as Box).size);
  report("class method", () => (b as Box).grow(1));
  report("class method !", () => b!.grow(1));
  report("closure field", () => (u as User).greet("x"));
  report("string length", () => (s as string).length);
  report("string method", () => (s as string).toUpperCase());
  report("string index", () => (s as string)[0]);
  report("string !", () => s!.length);
  report("list length", () => (xs as number[]).length);
  report("list index", () => (xs as number[])[1]);
  report("list index !", () => xs![1]);
  report("list method", () => (xs as number[]).join("-"));
  report("list push", () => (xs as number[]).push(3));
  kind("list spread", () => [...(xs as number[])].length);
  kind("list iterate", () => { let t = 0; for (const x of xs as number[]) t += x; return t; });
  report("map get", () => (m as Map<string, number>).get("k"));
  report("map size", () => m!.size);
  report("two deep", () => (u as User).tags.length);
  report("inner", () => (u as User).inner!.depth);
  report("write", () => { (u as User).name = "z"; return u!.name; });
  report("write !", () => { n!.name = "z"; return n!.name; });
  kind("destructure", () => { const { name } = u as User; return name; });
  report("local", () => { const v = u as User; return v.name; });
  report("local typed", () => { const v: User = u as User; return v.name; });
  report("optional chain", () => (u as User)?.name);
  kind("passed", () => { const f = (v: User): string => v.name; return f(u as User); });
}
for (const kind of [0, 1, 2]) {
  report("both !" + kind, () => both(kind)!.size);
  report("both as" + kind, () => (both(kind) as Box).grow(2));
}
