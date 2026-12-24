class Cell { next?: Cell; constructor(public id: number) {} }
class Mark extends Cell { label = "m"; }
const a = new Cell(1); const m = new Mark(2);
console.log(Object.keys(a).length, Object.keys(m).length);
