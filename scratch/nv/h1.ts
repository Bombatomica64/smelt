interface Node_ { id: number; next?: Node_ }
class Cell { next?: Cell; constructor(public id: number) {} }
const cells = [new Cell(0), new Cell(1)];
cells[0].next = cells[1]; cells[1].next = cells[0];
const views: Node_[] = cells;
console.log(views.length, views[0].next === views[1], views[1].id);
