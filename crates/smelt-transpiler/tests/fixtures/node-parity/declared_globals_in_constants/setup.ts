declare global { var peak: number; }
(globalThis as any).isEmptyish = (value: unknown): boolean => value === undefined || value === "";
(globalThis as any).limit = 7;
globalThis.peak = 3;
export {};
