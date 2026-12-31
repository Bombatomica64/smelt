class Shape { x = 1; visible: boolean = true; label = "s"; kind: number | string = 3; constructor(x: number) { this.x = x; }
  move(by: number): number { this.x += by; return this.x; }
  area(): number { return 0; } }
class Square extends Shape { side = 2; private hits = 0;
  constructor(x: number, side: number) { super(x); this.side = side; }
  area(): number { this.hits++; return this.side * this.side + this.x; }
  count(): number { return this.hits; } }
class Cube extends Square { depth: number | undefined = undefined; area(): number { this.side = this.side + super.area(); return this.side; } }
class Named extends Shape { title = "t"; }
class Holder<T> { value: T; size = 0; constructor(v: T) { this.value = v; } }
class NumHolder extends Holder<number> { extra = 5; bump(): number { this.value = this.value + 1; this.size += this.value; return this.size; } }
const all: Shape[] = [new Shape(1), new Square(2, 3), new Cube(4, 5), new Named(7)];
for (const s of all) { s.move(10); s.x = s.x + s.move(1); s.visible = !s.visible; s.kind = s.x; console.log(s.area(), s.x, s.visible, s.kind, JSON.stringify(s), Object.keys(s)); }
const cube = all[2];
if (cube instanceof Cube) { cube.depth = 9; cube.x++; console.log(cube, cube.count(), cube.depth, all[2].x); }
console.log(all);
const c2 = structuredClone({ x: 1 }); console.log(c2);
const h = new NumHolder(4); const base: Holder<number> = h; base.value = 10; console.log(h.bump(), base.size, base.value, h.extra, JSON.stringify(base));
const u: unknown = all[1]; const r = u as Record<string, unknown>; r["x"] = 99; r["side"] = 6; console.log(all[1].x, all[1].area(), Object.entries(all[1]));
class Bad extends Error { code = 4; retry = false; constructor(m: string) { super(m); this.name = "Bad"; } }
try { throw new Bad("no"); } catch (e) { if (e instanceof Bad) { e.code += 2; console.log(e.code, e.retry, e.message); } }
interface HasX { x: number; label: string } const seen: HasX = all[1]; seen.x = 5; seen.x += 2; console.log(all[1].x, seen.label);
class Link { weight = 0; name = ""; next: Link | null = null; }
class Heavy extends Link { extra = 1; }
const raw: any = { weight: 5, name: "a", next: null }; raw.next = raw;
const link = raw as Link; console.log(link.weight, link.next?.weight, link.next?.next?.name, link.next === link, new Heavy().extra);
