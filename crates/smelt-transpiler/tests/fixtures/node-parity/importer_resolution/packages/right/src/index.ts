import { unit } from "@/unit";
import { version } from "versioned";
// Installed for `left` and not here.
import type { Shape } from "shapes";
export const right = unit;
export const rightVersion = version;
export const describe = (shape: Shape): string => `a ${shape.name}`;
