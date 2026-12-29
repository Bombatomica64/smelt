import { unit } from "@/unit";
import { version } from "versioned";
import type { Kind } from "./hidden.ts";
import type { Shape } from "shapes";
export const left = unit;
export const leftVersion = version;
export const shout = (word: Kind) => word.toUpperCase();
export const doubled = (shape: Shape) => shape.width * 2 + shape.width;
