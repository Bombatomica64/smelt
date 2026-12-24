// A list of records whose field is an `int32`, seen as a list of records whose
// field is any number: each way to write the list through one name shows
// through the other.
import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
function push(): void {
  const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
  function f(ps: Loose[]): void { ps.push({ column: 1.5 }); }
  f(cs);
  console.log("push", cs.length);
}
function pushWhole(): void {
  const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
  function f(ps: Loose[]): void { ps.push({ column: 7 }); }
  f(cs);
  console.log("push whole", cs.length);
}
function alias(): void {
  const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
  const ls: Loose[] = cs;
  ls.push({ column: 1.5 });
  console.log("alias", cs.length);
}
function passedOn(): void {
  const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
  function g(ps: Loose[]): void { ps.push({ column: 1.5 }); }
  function f(ps: Loose[]): void { g(ps); }
  f(cs);
  console.log("passed on", cs.length);
}
function field(): void {
  const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
  class H { items: Loose[]; constructor(items: Loose[]) { this.items = items; } add(p: Loose): number { this.items.push(p); return this.items.length; } }
  const h = new H(cs);
  h.add({ column: 1.5 });
  console.log("field", cs.length);
}
function source(): void {
  const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
  const ls: Loose[] = cs;
  cs.push({ column: 9 });
  console.log("source", ls.length);
}
function index(): void {
  const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
  function f(ps: Loose[]): void { ps[0] = { column: 1.5 }; }
  f(cs);
  console.log("index", cs[0].column / 2);
}
function pop(): void {
  const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
  function f(ps: Loose[]): void { ps.pop(); }
  f(cs);
  console.log("pop", cs.length);
}
function splice(): void {
  const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
  function f(ps: Loose[]): void { ps.splice(0, 1); }
  f(cs);
  console.log("splice", cs.length);
}
function length(): void {
  const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
  function f(ps: Loose[]): void { ps.length = 0; }
  f(cs);
  console.log("length", cs.length);
}
function reverse(): void {
  const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
  function f(ps: Loose[]): void { ps.reverse(); }
  f(cs);
  console.log("reverse", cs[0].column);
}
function sort(): void {
  const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
  function f(ps: Loose[]): void { ps.sort((a, b) => b.column - a.column); }
  f(cs);
  console.log("sort", cs[0].column);
}
function sortRead(): void {
  const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
  function f(ps: Loose[]): number { ps.sort((a, b) => b.column - a.column); return ps[0].column; }
  f(cs);
  console.log("sort read", cs[0].column);
}
push();
pushWhole();
alias();
passedOn();
field();
source();
index();
pop();
splice();
length();
reverse();
sort();
sortRead();
