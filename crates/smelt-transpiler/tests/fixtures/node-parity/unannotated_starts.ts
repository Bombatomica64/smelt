// Variables and instances that start with nothing and get their type later.
function offsets(parts: string[]): number {
  let found = null;
  for (let i = 0; i < parts.length; i++) {
    if (!found) {
      found = [];
      for (let p = 0; p < 2; p++) found[p] = p * 2;
    }
  }
  return found ? found.length : -1;
}
console.log(offsets(["a"]), offsets([]));
function word(c: boolean) {
  let x = null;
  if (c) x = "a";
  return x;
}
console.log(word(true), word(false));
function either(c: boolean) {
  let x;
  if (c) x = "a";
  else x = 3;
  return x;
}
console.log(either(true), either(false));
function grown(c: boolean) {
  let x = null;
  if (c) {
    x = [];
    x.push(1);
  }
  return x === null ? 0 : x.length;
}
console.log(grown(true), grown(false));

class Tree<T> {
  kids: any = {};
  held: any[] = [];
  add(path: string[], value: T): void {
    let at: any = this;
    for (const part of path) at = at.kids[part] ||= new Tree();
    at.held.push(value);
  }
  get(path: string[]): T[] {
    let at: any = this;
    for (const part of path) at = at.kids[part];
    return at.held;
  }
}
const tree = new Tree<string>();
tree.add(["a", "b"], "x");
tree.add(["a", "b"], "y");
console.log(tree.get(["a", "b"]).join());
class Chain<T> {
  next: Chain<T> | undefined;
  value: T | undefined;
  grow(value: T): Chain<T> {
    const link: Chain<T> = new Chain();
    link.value = value;
    this.next = new Chain();
    this.next.value = value;
    return link;
  }
}
const chain = new Chain<number>();
console.log(chain.grow(3).value, chain.next?.value);
