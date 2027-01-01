import { Tagged, Both } from "./lib.ts";
class Point { constructor(public x: number) {} twice() { return this.x * 2; } }
class Pixel extends Tagged(Point) { colour = "red"; show() { return this.label() + this.colour + this.twice(); } }
console.log(new Pixel(4).show());
const P = Both(Point);
console.log(new P(5).label(), new P(5).twice(), new P(1) instanceof Tagged(Point));
