export interface DecoratorContext { kind: "other"; size: number }
export function make(size: number): DecoratorContext { return { kind: "other", size }; }
