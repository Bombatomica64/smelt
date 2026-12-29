export {};
// A property that holds a record or a value of another kind, given an object of another
// type through a wider view: the object stays the one that was stored.
interface Dot { x: number; y: number }
interface Spot { x: number; y: number; name: string }
interface Label { text: string }
interface Mark { at: Dot | string | number[] | null }
interface Wide { at: Dot | Label | string | number[] | null }
class Pin { constructor(public x: number, public y: number) {} get sum(): number { return this.x + this.y; } far(): number { return Math.hypot(this.x, this.y); } }
interface Board { pin: Pin | string }
interface Free { pin: Dot | string }

const at = (v: Dot | string | number[] | null): string =>
  v === null ? "null" : typeof v === "string" ? `text ${v}` : Array.isArray(v) ? `list ${v.length}` : `dot ${v.x},${v.y}`;

function put(o: Wide, v: Wide["at"]): void { o.at = v; }

const mark: Mark = { at: { x: 1, y: 2 } };
const wide: Wide = mark;
const spot: Spot = { x: 3, y: 4, name: "s" };
put(mark, spot);
console.log(mark.at === spot, at(mark.at), JSON.stringify(mark), wide.at === spot);
spot.x = 9;
console.log(at(mark.at), JSON.stringify(wide.at));
for (const v of ["a", [1, 2], null] as Wide["at"][]) { put(mark, v); console.log(at(mark.at), JSON.stringify(mark), mark.at === v); }
const label: Label = { text: "l" };
put(mark, label);
console.log(wide.at === label, JSON.stringify(mark), wide.at);
let got = "none";
try { got = at(mark.at); } catch (e) { got = e instanceof TypeError ? "TypeError" : "other"; }
console.log(got === "none" ? "none" : "read");
mark.at = "back";
console.log(wide.at, at(mark.at));

const board: Board = { pin: new Pin(3, 4) };
const free: Free = board;
console.log(free.pin === board.pin, typeof board.pin === "string" ? 0 : board.pin.far());
const dot: Dot = { x: 6, y: 8 };
free.pin = dot;
console.log(free.pin === dot, JSON.stringify(board));
const say = (f: () => unknown): string => { try { return String(f()); } catch (e) { return e instanceof TypeError ? "TypeError" : "other"; } };
console.log(say(() => (board.pin as Pin).far()), say(() => (board.pin as Pin).x));
free.pin = "p";
console.log(board.pin, JSON.stringify(free));
