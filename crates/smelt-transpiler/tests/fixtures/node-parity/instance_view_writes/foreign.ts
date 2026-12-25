// A record that is no instance of the field's class, written through the view.
interface Link { id: number; next?: Link }
class Cell { next?: Cell; constructor(public id: number) {} }
const a = new Cell(1);
const view: Link = a;
const plain: Link = { id: 2 };
view.next = plain;
console.log(view.next === plain, view.next.id, "next" in a, Object.keys(a).join());
console.log(JSON.stringify(a), JSON.stringify(view));
console.log(a);
plain.id = 3;
console.log(view.next!.id, JSON.stringify(view));
view.next = undefined;
console.log(view.next, "next" in a, Object.keys(a).join(), JSON.stringify(a));
view.next = plain;
delete view.next;
console.log(view.next, "next" in a, Object.keys(a).join(), JSON.stringify(a));
a.next = new Cell(4);
console.log(view.next!.id, JSON.stringify(view));
plain.next = a;
view.next = plain;
console.log(view.next!.next === view, view.next!.next!.id);
export {};
