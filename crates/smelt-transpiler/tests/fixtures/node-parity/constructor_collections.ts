// A constructor and super.method take rest lists, and write the collections they are given.
class Point { x = 0; y = 0; }
class Mover { constructor(p: Point) { p.x = 5; } }
class Sets { s: Set<number>; m: Map<string, number>; r: Record<string, number>; constructor(s: Set<number>, m: Map<string, number>, r: Record<string, number>) { s.add(1); m.set("a", 1); r.k = 2; this.s = s; this.m = m; this.r = r; } }
class Base { constructor(xs: number[]) { xs.push(1); } }
class Derived extends Base { constructor(xs: number[]) { super(xs); xs.push(2); } }
class Silent extends Base {}
class Self { kids: Self[]; constructor(...kids: Self[]) { this.kids = kids; } grow(): Self { return new Self(this, new Self()); } static make(): Self { return new this(new Self(), new Self()); } }
class Greeter { hi(...names: string[]): string { return names.join("+"); } }
class Loud extends Greeter { hi(...names: string[]): string { return super.hi(...names, "!") + super.hi(...names); } }
const p = new Point(); new Mover(p); console.log(p);
const s = new Set([0]); const m = new Map<string, number>(); const r: Record<string, number> = {}; const held = new Sets(s, m, r); console.log(s, m, r, held.s === s);
const xs: number[] = []; new Derived(xs); new Silent(xs); console.log(xs);
console.log(new Self().grow().kids.length, Self.make().kids.length, new Loud().hi("a", "b"));
