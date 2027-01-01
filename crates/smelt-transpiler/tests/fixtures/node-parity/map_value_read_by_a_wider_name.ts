interface Rec { name: string; count: number; tags: string[] }
type Narrow = Map<string, Rec>;
type Wide = Map<string, Rec | string>;

const rec = (name: string, count: number): Rec => ({ name, count, tags: [name, name + '!'] });
const narrow = (): Narrow => new Map([['a', rec('a', 1)], ['b', rec('b', 2)]]);
const show = (found: Rec): string => `${found.name}:${found.count}:${found.tags.join('+')}`;

function byNarrow(items: Narrow, key: string): string {
  const found = items.get(key);
  if (found === undefined) return 'none';
  return show(found);
}

function byWide(items: Wide, key: string): string {
  const found = items.get(key);
  if (found === undefined) return 'none';
  return typeof found === 'string' ? `text ${found}` : show(found);
}

const own = narrow();
const wide: Wide = own;
console.log(byNarrow(own, 'a'), byWide(wide, 'a'), byNarrow(own, 'z'), byWide(wide, 'z'));
wide.set('k', 'free');
console.log(byNarrow(own, 'a'), byWide(wide, 'a'), byWide(wide, 'k'), own.size);
wide.set('b', rec('bb', 20));
console.log(byNarrow(own, 'b'), byWide(wide, 'b'));

// Written by the other name while the value of the first is still used.
function heldByNarrow(items: Narrow, other: Wide): string {
  const found = items.get('a');
  if (found === undefined) return 'none';
  other.set('a', 'taken');
  return show(found);
}
function heldByWide(items: Wide, other: Narrow): string {
  const found = items.get('b');
  if (found === undefined) return 'none';
  other.set('b', rec('new', 9));
  return typeof found === 'string' ? found : show(found);
}
function heldByNoType(items: Narrow, other: any): string {
  const found = items.get('a');
  if (found === undefined) return 'none';
  other.set('a', 'taken');
  return show(found);
}
function heldInACallback(items: Narrow, act: () => void): string {
  const found = items.get('a');
  if (found === undefined) return 'none';
  act();
  return show(found);
}
const held = narrow();
console.log(heldByWide(held, held), byNarrow(held, 'b'));
console.log(heldByNarrow(held, held), byWide(held, 'a'), byNarrow(held, 'b'));

const untyped = narrow();
console.log(heldByNoType(untyped, untyped), untyped.has('a'), byNarrow(untyped, 'b'));
const called = narrow();
const calledWide: Wide = called;
console.log(heldInACallback(called, () => { calledWide.set('a', 'taken'); }), byWide(called, 'a'), called.size);

// Through a name of no type.
const loose = narrow();
const any: any = loose;
any.set('k', 'free');
console.log(byNarrow(loose, 'a'), byNarrow(loose, 'b'), loose.size, any.get('k'));

// Seen wider only as a part of another object.
interface Shelf<V> { byName: Map<string, V> }
const shelf: Shelf<Rec> = { byName: narrow() };
const wideShelf: Shelf<Rec | string> = shelf;
wideShelf.byName.set('k', 'free');
console.log(byNarrow(shelf.byName, 'a'), byWide(wideShelf.byName, 'k'), byWide(wideShelf.byName, 'b'));
