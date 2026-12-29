// What the other modules ask for.
const isCallable = (value: any): value is Function => !!(value && value.constructor && value.call && value.apply);
export type Step<V> = { ends: boolean; next: V[] };
export const halted = <V>(): Step<V> => ({ ends: true, next: [] });
export function limited<V>(count: number): (value: V) => Step<V> {
  let left = count;
  return (value) => { left -= 1; return { ends: left <= 0, next: [value] }; };
}
export function repeated<T>(count: number, item: T | ((at: number) => T)): T[] {
  const make = isCallable(item) ? item : () => item;
  const made: T[] = [];
  for (let at = 0; at < count; at++) made.push(make(at));
  return made;
}
export function kept<T>(item: T): T { return item; }
