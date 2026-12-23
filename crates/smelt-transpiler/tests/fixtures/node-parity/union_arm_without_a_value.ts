// A type argument of `never` leaves an arm that no value can be in.
type State<T> = { matched: true; value: T } | { matched: false; value: undefined };
type Opt<T> = { some: true; got?: T } | { some: false };
const none: State<never> = { matched: false, value: undefined };
function show(s: State<number>): string {
  return s.matched ? `yes ${s.value + 1}` : "no";
}
class Holder<T> {
  constructor(private state: State<T>) {}
  text(): string { return this.state.matched ? `held ${String(this.state.value)}` : "empty"; }
  put(value: T): Holder<T> { return new Holder<T>({ matched: true, value }); }
}
function first<T>(s: State<T>, other: T): T { return s.matched ? s.value : other; }
console.log(show(none), show({ matched: true, value: 4 }));
console.log(new Holder<string>(none).text(), new Holder<string>(none).put("x").text());
console.log(first<number>(none, 7), first(none as State<string>, "z"));
const wide: State<number> = none;
console.log(wide === none, JSON.stringify(none), Object.keys(none).join(), none.matched, none.value);
const opt: Opt<never> = { some: true };
console.log(JSON.stringify(opt), opt.some);
const list: State<never>[] = [none];
const numbers: State<number>[] = [...list, { matched: true, value: 1 }];
console.log(numbers.map(show).join());
