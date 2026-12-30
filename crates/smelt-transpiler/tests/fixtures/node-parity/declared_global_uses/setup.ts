declare global { var unit: string; var size: number; function scale(value: number): number; }
globalThis.unit = "px";
globalThis.size = 4;
globalThis.scale = (value) => value * size;
export {};
