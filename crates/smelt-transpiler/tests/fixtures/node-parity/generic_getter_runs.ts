// A generic class's getter runs once for each read of the property.
let runs = 0;
class Cell<T> {
  constructor(private held: T, private empty: T) {}
  get value(): T { runs++; return runs % 2 ? this.held : this.empty; }
  get maybe(): T | undefined { runs++; return runs % 2 ? this.held : undefined; }
  get self(): Cell<T> { runs++; return this; }
}
const show = (label: string, value: unknown): void => { console.log(label, value, runs); runs = 0; };
const n = new Cell<number>(4, 0);
const s = new Cell<string>("full", "");
if (n.value) show("if", 1); else show("else", 0);
show("or", n.value || 9);
show("ternary", s.value ? s : "none");
show("typeof", typeof n.value);
show("typeof", typeof n.maybe === "number" ? "number" : "other");
show("coalesce", s.maybe ?? "gone");
show("not", !s.value);
show("and", s.value && s.self === s);
show("chain", n.self.self.value);
interface View { readonly value: number; readonly maybe?: number }
const v: View = n;
if (v.value) show("view if", 1); else show("view else", 0);
show("view or", v.value || 8);
show("view ternary", v.maybe ? "yes" : "no");
show("view typeof", typeof v.value);
function read<T>(c: Cell<T>, other: T): T { return c.value || other; }
show("generic or", read(n, 6));
function kind<T>(c: Cell<T>): string { return typeof c.value; }
show("generic typeof", kind(s));
const lit = { get value() { runs++; return runs === 1 ? 5 : 0; } };
if (lit.value) show("literal if", 1); else show("literal else", 0);
show("literal or", lit.value || 3);
show("literal typeof", typeof lit.value);
export {};
