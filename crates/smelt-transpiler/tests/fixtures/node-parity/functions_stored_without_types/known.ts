function counts(...given: unknown[]): number { return given.length; }
type Say = (text: string, times?: number) => string | number;

// Nothing without a type gets to these: their calls stay plain.
class Closed { murmur: Say = (text, times) => text + "/" + String(times); }
export function closed(field: Closed): string | number { return field.murmur("a"); }
const held: Say[] = [counts];
const one = new Closed();
console.log(held[0]!("a"), closed(one), one.murmur.name, one.murmur.length);
one.murmur = (text) => "again " + text;
console.log(closed(one));
