interface Slot { next?: Slot; id: number }
class Square { next?: Square; id = 1; }
const square = new Square();
const seen: Slot = square;
square.id = 4;
square.next = square;
console.log(seen === square, seen.next!.id);
