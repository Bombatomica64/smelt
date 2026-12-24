interface Link { id: number; next?: Link }
class Cell { next?: Cell; constructor(public id: number) {} }
class Mark extends Cell { label = "m"; }
const m = new Mark(1);
m.next = new Mark(5);
const c: Cell = m;
const view: Link = c;
view.next = { id: 2 };
console.log(c.next!.id, m.next!.id);
export {};
