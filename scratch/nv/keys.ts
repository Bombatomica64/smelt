class Cell { next?: Cell; constructor(public id: number) {} }
const a = new Cell(1);
console.log(Object.keys(a).length);
a.next = a; a.next = undefined;
console.log(Object.keys(a).length, "next" in a);
