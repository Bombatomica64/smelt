// The argument that alone mentions the parameter is left out.
interface Parcel { id: number }
class Bell<T> {
  rings: T[] = [];
  ring(item: T): number { this.rings.push(item); return this.rings.length; }
  heard<U>(read?: (item: T) => U): number { return read ? this.rings.map((item) => read(item)).length : -1; }
  first<U>(other?: U): T | U | undefined { return this.rings.length > 0 ? this.rings[0] : other; }
}
function said<T>(value?: T): string { return value === undefined ? "none" : String(value); }
function after<T, U>(value: T, next?: (value: T) => U, last?: U): string { return next ? String(next(value)) : last === undefined ? "end" : String(last); }
const bell = new Bell<Parcel>();
console.log(said(), said<number>(), said<number | null>(), said(4), said<Parcel>() + said("x"));
console.log(after(1), after({ id: 2 }), after(3, (n) => n + 1), after("a", undefined, 5));
console.log(bell.heard(), bell.first(), bell.first(7), bell.ring({ id: 1 }), bell.heard((p) => p.id), bell.first("no"));
