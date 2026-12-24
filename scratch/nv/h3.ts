interface Node_ { id: number; next?: Node_ }
class Cell { next?: Cell; constructor(public id: number) {} get me(): Node_ { return this; } }
const a = new Cell(1); a.next = a;
console.log(a.me.id, a.me === a.next);
