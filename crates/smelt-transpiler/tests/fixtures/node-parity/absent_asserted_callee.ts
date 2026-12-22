// Calling a function that is absent, through `!` or `as`, throws a `TypeError`
// naming the callee, after the arguments ran.
type F = (n: number) => number;
const twice: F = (n) => n * 2;
function pick(there: boolean): F | undefined { return there ? twice : undefined; }
function pickNull(there: boolean): F | null { return there ? twice : null; }
function attempt(name: string, run: () => unknown): void {
  try { console.log(name, run()); } catch (e) { console.log(name, e instanceof TypeError); }
}
interface Holder { step?: F; }
const empty: Holder = {};
const full: Holder = { step: twice };
attempt("as present", () => (pick(true) as F)(1));
attempt("as absent", () => (pick(false) as F)(1));
attempt("as null", () => (pickNull(false) as F)(1));
attempt("bang present", () => pick(true)!(2));
attempt("bang absent", () => pick(false)!(2));
attempt("bang null", () => pickNull(false)!(2));
attempt("field as", () => (empty.step as F)(3));
attempt("field bang", () => empty.step!(3));
attempt("field full", () => (full.step as F)(3));
let ran = 0;
function arg(): number { ran++; return 1; }
attempt("argument first", () => (pick(false) as F)(arg()));
console.log(ran);
attempt("held", () => { const f = pick(false) as F; return f(1); });
attempt("void", () => { const g = (undefined as (() => void) | undefined); (g as () => void)(); return "ran"; });
{
  type R = (...xs: number[]) => number;
  function message(run: () => unknown): string {
    try { return String(run()); } catch (e) { return e instanceof TypeError ? e.message : "other"; }
  }
  interface Holder { step?: F; list?: R; inner: { deep?: F | null }; }
  const h: Holder = { inner: {} };
  const table: { [name: string]: F | undefined } = {};
  class Runner { private go?: F; #hidden?: F; run(): number { return this.go!(1); } hide(): number { return this.#hidden!(1); } }
  let log = "";
  function arg(n: number): number { log += n; return n; }
  function local(f?: F): number { return f!(arg(1)); }
  function caught(f: F | null): string { try { return String(f!(arg(2))); } catch (e) { return "caught " + (e as Error).message; } finally { log += "f"; } }
  console.log(message(() => (pick(false) as F)(1)));
  console.log(message(() => pick(false)!(1)));
  console.log(message(() => h.step!(1)));
  console.log(message(() => h.inner.deep!(1)));
  console.log(message(() => table["a"]!(1)));
  console.log(message(() => h.list!(...[1, 2])));
  console.log(message(() => new Runner().run()), message(() => new Runner().hide()));
  console.log(message(() => local()), message(() => local(twice)));
  console.log(caught(null), caught(twice), log);
}
