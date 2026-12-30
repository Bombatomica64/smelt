export {};
// A generic record written back through a view that shows less of it.
interface Box<T> { item: T; size: number }
interface Seen<T> { item: T }
interface HasBox { box: Box<number>; name: string }
interface HasSeen { box: Seen<number> }
const h: HasBox = { box: { item: 1, size: 1 }, name: "h" };
const other: HasBox = { box: { item: 5, size: 2 }, name: "o" };
function move(to: HasSeen, from: HasSeen): void { to.box = from.box; to.box.item += 1; }
move(h, other);
console.log(h.box.item, h.box.size, other.box.item, h.box === other.box);
function put(to: HasSeen): void { to.box = { item: 9 }; }
put(h);
console.log(JSON.stringify(h));
