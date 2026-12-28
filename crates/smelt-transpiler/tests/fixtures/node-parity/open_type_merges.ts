import { make, Shape } from "./open_type_merged.ts";
import type { Before } from "./open_type_merged.ts";
const before: Before = make();
before.early += 1;
console.log(before.early + 1, before);
const list: Before[] = [before, { early: 2 }];
console.log(list.map((item) => item.early * 2).join());
const shape: Shape = new Shape();
console.log(shape.side + 1, shape);
