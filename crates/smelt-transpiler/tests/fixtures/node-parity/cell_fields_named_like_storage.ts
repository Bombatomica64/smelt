// Members and classes named like what an object's storage is made of.
class Item {
  deref: number; borrow: number; get: number; set = 1; swap = 2; replace = 3; take = 4;
  smelt_rest = 5; smelt_cells = 6; clone: number; label: string; borrow_mut: string;
  constructor(n: number, label: string) {
    this.deref = n; this.borrow = n + 1; this.get = n + 2; this.clone = n + 3;
    this.label = label; this.borrow_mut = label + "!";
  }
  bump(): number { this.deref++; this.borrow++; this.get++; this.set++; this.swap++; this.replace++; this.take++; this.smelt_rest++; this.smelt_cells++; this.clone++; this.borrow_mut += "?"; return this.deref; }
}
class ItemShared { n = 1; text = "shared"; up(): number { this.n++; return this.n; } }
class ItemInner { n = 10; text = "inner"; up(): number { this.n++; return this.n; } }
class ItemCells { n = 20; text = "cells"; up(): number { this.n++; return this.n; } }
class Methods {
  n = 0; text = "m";
  deref(): number { return this.n; }
  deref_mut(): number { return this.n + 1; }
  borrow(): string { return this.text; }
  borrow_mut(): string { this.text += "+"; return this.text; }
  try_borrow(): boolean { return this.n > 0; }
  get(): number { return this.n; }
  set(n: number): void { this.n = n; }
  swap(other: Methods): void { const n = this.n; this.n = other.n; other.n = n; }
  replace(n: number): number { const was = this.n; this.n = n; return was; }
  take(): number { const was = this.n; this.n = 0; return was; }
  smelt_cells(): number { return this.n * 2; }
  smelt_any(): string { return "any"; }
  smelt_class_name(): string { return "name"; }
}
class Base { n = 1; label = "base"; smelt_cells(): string { return "base cells"; } borrow(): number { return this.n; } deref(): string { return this.label; } }
class Derived extends Base { m = 2; note = "note"; smelt_cells(): string { return "own " + super.smelt_cells(); } borrow(): number { return super.borrow() + this.m; } swap(): void { const t = this.n; this.n = this.m; this.m = t; } }
class BaseSmeltCell { n = 7; text = "trait"; up(): number { this.n++; return this.n; } }
class BaseShared extends Base { extra = 3; up(): number { this.extra++; this.n++; return this.extra + this.n; } }
const item = new Item(1, "a");
const same = item;
same.bump();
console.log(item.deref, item.borrow, item.get, item.set, item.swap, item.replace, item.take, item.smelt_rest, item.smelt_cells, item.clone, item.label, item.borrow_mut, same === item);
const shared = new ItemShared(); const inner = new ItemInner(); const cells = new ItemCells(); const cell = new BaseSmeltCell();
shared.up(); inner.up(); cells.up(); cell.up();
console.log(shared.n, shared.text, inner.n, inner.text, cells.n, cells.text, cell.n, cell.text);
const a = new Methods(); const b = a; const c = new Methods();
b.set(5); c.set(8); a.swap(c);
console.log(a.get(), c.get(), b.deref(), b.deref_mut(), b.borrow(), b.borrow_mut(), b.try_borrow(), a.text);
console.log(a.replace(3), a.take(), a.n, c.smelt_cells(), c.smelt_any(), c.smelt_class_name(), a === b);
const all: Base[] = [new Base(), new Derived(), new BaseShared()];
for (const one of all) { one.n += 10; console.log(one.smelt_cells(), one.borrow(), one.deref(), one.n); if (one instanceof Derived) { one.swap(); console.log(one.n, one.m, one.note); } if (one instanceof BaseShared) console.log(one.up(), one.extra); }
