// A value read for the last time is handed over instead of copied. What the
// program can see must not change: other handles of the same object, a value a
// template needs twice, and objects freed earlier than their scope ends.

interface Item {
  name: string;
  tags: string[];
}
type Shape = { kind: 'a'; size: number } | { kind: 'b'; label: string };

function item(name: string): Item {
  return { name, tags: [name + '!'] };
}

// Handed to an erased slot, then changed through another handle.
function erased(): string {
  const first = item('one');
  const other = first;
  const box: unknown[] = [];
  box.push(first);
  other.name = 'renamed';
  other.tags.push('more');
  return JSON.stringify(box);
}

// Two reads in one statement: neither is a handover of the other's value.
function twice(text: string): string[] {
  const local = text + '-';
  return [local, local + local];
}

function optional(given: Item | undefined): unknown {
  const held = given;
  return held;
}

function nullish(given: string | null | undefined): unknown {
  const held = given;
  return held;
}

function union(shape: Shape): unknown {
  const held = shape;
  return held;
}

function radix(value: unknown): string {
  const held = value;
  return (held as number).toString(16);
}

function collections(): string {
  const names = new Set(['x', 'y']);
  const entries = new Map([['k', item('v')]]);
  const list = [3, 1, 2];
  const lent = list;
  const packed: unknown = [names, entries, list];
  lent.push(4);
  const [set, map, numbers] = packed as [Set<string>, Map<string, Item>, number[]];
  return `${set.size} ${map.get('k')?.name} ${numbers.join(',')}`;
}

// The iterator is live: it sees what is added after it was made.
function iterators(): string {
  const source = new Set(['a']);
  const alias = source;
  const walk = source.values();
  alias.add('b');
  return [...walk].join('');
}

// Each key dies in its turn, and the next may take its place in memory.
function weakKeys(): number {
  const seen = new WeakMap<object, number>();
  let hits = 0;
  for (let i = 0; i < 200; i++) {
    const key: Item = item('k' + i);
    if (seen.has(key)) hits++;
    seen.set(key, i);
  }
  return hits;
}

function identities(): number {
  const seen = new Set<unknown>();
  for (let i = 0; i < 200; i++) {
    const made = item('i' + i);
    const wrapped: unknown = made;
    seen.add(wrapped);
  }
  return seen.size;
}

// A cycle nothing else reaches, and one the program still holds.
class Node2 {
  name: string;
  parent: Node2 | undefined;
  children: Node2[] = [];
  constructor(name: string) {
    this.name = name;
  }
  add(child: Node2): Node2 {
    child.parent = this;
    this.children.push(child);
    return child;
  }
}

function cycles(): string {
  let kept: Node2 | undefined;
  for (let i = 0; i < 3000; i++) {
    const root = new Node2('root' + i);
    const leaf = root.add(new Node2('leaf' + i));
    leaf.add(new Node2('deep' + i));
    if (i === 1500) kept = leaf;
  }
  return `${kept?.parent?.name} ${kept?.children[0]?.name} ${kept?.children[0]?.parent === kept}`;
}

// A handler and a `finally` read what the body handed over.
function handler(): string {
  const text = 'text'.repeat(2);
  const seen: string[] = [];
  try {
    seen.push(text);
    throw new Error('stop');
  } catch {
    seen.push(text);
  } finally {
    seen.push(text.toUpperCase());
  }
  return seen.join();
}

async function later(): Promise<string> {
  const made = item('later');
  const waiting = Promise.resolve(made);
  const got = await waiting;
  return got.name + got.tags.length;
}

console.log(erased());
console.log(twice('t'));
console.log(optional(item('o')), optional(undefined));
console.log(nullish('s'), nullish(null), nullish(undefined));
console.log(union({ kind: 'a', size: 1 }), union({ kind: 'b', label: 'l' }));
console.log(radix(255));
console.log(collections());
console.log(iterators());
console.log(weakKeys(), identities());
console.log(cycles());
console.log(handler());
later().then((text) => console.log(text));
