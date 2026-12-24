import { note } from "./log.ts";
import type { Shapes } from "./shapes.ts";
import "./shapes.ts";
const shapes: Shapes = [{ size: 2 }];
note("first " + String(shapes.length) + ";");
export const width = shapes.length + 1;
