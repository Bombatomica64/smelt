export type Made = new (...args: any[]) => object;
export function wide<T extends Made>(value: T, _context: ClassDecoratorContext) { return class extends value { wide = true; }; }
