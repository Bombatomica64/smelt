export const seen: string[] = [];
export function note(value: Function, context: ClassMethodDecoratorContext): void { seen.push(`${typeof value} ${String(context.name)} ${context.private}`); }
export function traced<This, A extends unknown[], R>(value: (this: This, ...args: A) => R, context: ClassMethodDecoratorContext<This, (this: This, ...args: A) => R>) {
  return function (this: This, ...args: A): R { seen.push(`in ${String(context.name)}`); return value.call(this, ...args); };
}
