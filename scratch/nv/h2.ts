interface Node_ { id: number; next?: Node_ }
class Cell { next?: Cell; constructor(public id: number) {} }
const a = new Cell(1); a.next = a;
const view: Node_ = a;
console.log(view.id, view.next === view);
