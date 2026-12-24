interface Slot { side: number | string }
class Square { side = 1; }
const square = new Square();
const seen: Slot = square;
square.side = 4;
console.log(seen === square, seen.side);
