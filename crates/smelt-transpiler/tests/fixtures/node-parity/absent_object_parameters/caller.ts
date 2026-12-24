import { Box } from "./main.ts";
import type { Part } from "./types.ts";

export function make(p: Part): string { return new Box(p).held; }
