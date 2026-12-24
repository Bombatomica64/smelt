// `this` in a method is the instance; subclasses answer with their own code.
interface Shape { name: string; area: number; grow(by: number): void; describe?(): string }
class Square { name = "square"; constructor(public side: number) {} get area() { return this.side * this.side; } grow(by: number) { this.side += by; } }
class Named extends Square { describe() { return this.name + ":" + this.area; } get area() { return super.area + 1; } }
function use(shape: Shape): string { shape.grow(1); shape.name += "!"; return `${shape.name} ${shape.area} ${shape.describe?.() ?? "-"}`; }
const square = new Square(2); const named = new Named(3);
console.log(use(square), square.side, square.name);
console.log(use(named), named.side, named.area);
const both: Square[] = [square, named];
for (const one of both) { const seen: Shape = one; seen.grow(1); console.log(one.side, seen.area, seen === one); }
const grow = (named as Shape).grow; try { grow.call(named, 1); } catch { console.log("lost"); }
console.log(named.side);
interface Link { id: number; readonly peer: Link; self(): Link }
class Cell { peerCell: Cell | null = null; constructor(public id: number) {} get peer(): Cell { return this.peerCell ?? this; } self(): Cell { return this; } }
const a = new Cell(1); const b = new Cell(2); a.peerCell = b; b.peerCell = a;
const link: Link = a;
link.peer.id = 20; console.log(b.id, link.peer.peer === link, link.peer.peer.peer.id, link.self() === link);
link.self().id = 10; console.log(a.id, Object.keys(link).join(), "id" in link);
interface Pick2 { id: number }
const less: Pick2 = link; less.id = 11; console.log(a.id, less === link);
const spread = { ...link }; console.log(spread.id);
interface Tagged { id: number; tag?: string; peer: Link }
const tagged: Tagged = a; tagged.tag = "t"; console.log(tagged.tag, JSON.stringify(Object.keys(a)), a.id);
export {};
