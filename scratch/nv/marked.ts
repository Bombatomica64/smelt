interface Link { id: number; next?: Link }
interface Any2 { id: number }
class Cell { next?: Cell; constructor(public id: number) {} up(): number { return this.id + 1; } }
class Mark extends Cell { label = "m"; up(): number { return this.id + 2; } }
const m = new Mark(1);
m.next = new Mark(5);
const c: Cell = m;
const view: Link = c;
view.next = { id: 2 };
console.log(c.next!.id, m.next!.id);
