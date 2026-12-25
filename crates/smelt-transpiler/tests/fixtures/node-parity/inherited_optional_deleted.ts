// An optional property a subclass inherits, deleted and asked for through either class.
class Cell { next?: Cell; constructor(public id: number) {} }
class Mark extends Cell { label = "m"; }
class Deep extends Mark { note?: string = "n"; }
const m = new Mark(1);
m.next = new Mark(5);
console.log(m.next.id, "next" in m);
delete m.next;
console.log(m.next === undefined, "next" in m, Object.keys(m).join());
const c: Cell = m;
c.next = new Cell(3);
console.log(m.next!.id, Object.keys(m).sort().join(), Object.keys(c).length);
const d = new Deep(7);
d.next = m;
delete d.note;
console.log(d.next.id, "note" in d, "next" in d, Object.keys(d).join());
delete (d as Cell).next;
console.log("next" in d, d.next, d);
export {};
