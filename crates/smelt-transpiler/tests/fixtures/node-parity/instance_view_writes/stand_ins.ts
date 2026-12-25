interface Link { id: number; next?: Link }
class Cell { next?: Cell; constructor(public id: number) {} }
const a = new Cell(1);
const view: Link = a;
const plain: Link = { id: 2 };
view.next = plain;
console.log(a.next === plain, a.next === view.next, a.next === a.next, a.next!.id);
export {};
