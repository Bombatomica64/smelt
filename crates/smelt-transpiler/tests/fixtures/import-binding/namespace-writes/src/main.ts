import { Point, area, Log } from "./shapes.ts";
import { Counter } from "./counter.ts";
import { level } from "./re.ts";
import * as Shapes from "./shapes.ts";

const p = Point.add(Point.origin, new Point(2, 3));
Log.push("main");
area.scale = 3;
console.log(p.x, p.y, area(2, 5), Log.dump());

Counter.n = 10;
console.log(Counter.bump());
Counter.n += 5;
console.log(Counter.bump());
Counter.n++;
console.log(Counter.bump(), Counter.n);

level.value += 1;
level.value++;
console.log(level());

function grow(): void { Shapes.area.scale = Shapes.area.scale * 2; }
grow();
console.log(area(1, 1), Shapes.area(1, 1));
