// An element that is not there is `undefined` in every place that takes any value.
function slot<T>(items: T[]): string {
  const item = items[items.length];
  const loose: unknown = item;
  return typeof loose;
}
function listed<T>(items: T[]): string {
  const item = items[items.length];
  const loose: unknown[] = [item];
  return typeof loose[0];
}
function called<T>(items: T[], ask: (item: unknown) => string): string {
  const item = items[items.length];
  return ask(item);
}
function record<T>(items: T[], asks: Record<string, (item: unknown) => string>): string {
  const item = items[items.length];
  return asks.ask(item);
}
function erased<T>(items: T[], ask: any): string {
  const item = items[items.length];
  return ask(item);
}
function member<T>(items: T[], asks: any): string {
  const item = items[items.length];
  return asks.ask(item);
}
const say = (item: unknown): string => typeof item;
function plain<T>(items: T[]): boolean {
  const held: Record<string, unknown> = { ask: (item: T): boolean => item === undefined };
  const item = items[items.length];
  return (held.ask as (item: T) => boolean)(item);
}
console.log(slot(["a"]), listed(["a"]), called(["a"], say), record(["a"], { ask: say }), erased(["a"], say), member(["a"], { ask: say }));
console.log(slot([1]), listed([1]), called([1], say), record([1], { ask: say }), erased([1], say), member([1], { ask: say }));
console.log(plain(["a"]), plain([1]));
