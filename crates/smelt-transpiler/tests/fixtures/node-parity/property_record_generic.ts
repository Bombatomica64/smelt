// Generic shapes at the property.
interface Box<T> { item: T }
interface Cell<T> { item: T }
interface HasBox { box: Box<number>; name: string }
interface HasCell { box: Cell<number> }
interface List2<T> { value: T; next: List2<T> | null }
interface Chain<T> { value: T; next: Chain<T> | null }
function bump(h: HasCell): void { h.box.item += 1; }
function put(h: HasCell): void { h.box = { item: 50 }; }
const h: HasBox = { box: { item: 1 }, name: "h" }; const box = h.box;
bump(h); console.log(box.item, h.box === box); put(h); console.log(h.box.item, JSON.stringify(h));
const l: List2<string> = { value: "a", next: { value: "b", next: null } };
function last(c: Chain<string>): void { let at = c; while (at.next) at = at.next; at.value = "z"; at.next = { value: "end", next: null }; }
last(l); console.log(JSON.stringify(l));
export {};
