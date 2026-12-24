// `this` in a generic class: the receiver keeps its type arguments.

class Box<T> {
  items: T[] = [];
  next: this | null = null;
  put(x: T): this { this.items.push(x); return this; }
  link(o: this): this { this.next = o; return this; }
  async ready(): Promise<this> { return this; }
}
class Big<T> extends Box<T> { size = 0; grow(): this { this.size++; return this; } }
const n = new Box<number>().put(1).put(2);
const t = new Box<string>().put("a").link(new Box<string>().put("b"));
console.log(n.items.join(), t.items.join(), t.next?.put("c").items.join(), t.next?.items.length);
const g = new Big<string>().put("x").grow().link(new Big<string>().grow().grow());
console.log(g.size, g.next?.size, g.next?.grow().put("y").size, g.next?.items[0]);
g.ready().then((r) => { r.grow().put("z"); console.log(r === g, g.size, g.items.join()); });

class Tree<T> {
  kids: this[] = [];
  parent: this | null = null;
  value: T;
  constructor(value: T) { this.value = value; }
  add(kid: this) { kid.parent = this; this.kids.push(kid); return this; }
  root(): this { return this.parent ? this.parent.root() : this; }
  get self() { return this; }
  get up(): this | null { return this.parent; }
}
class Tab<T> extends Tree<T> {
  open = false;
  show() { this.open = true; return this; }
  override add(kid: this) { const at = super.add(kid); at.show(); return at; }
  first() { return super.self.show(); }
}
const root = new Tab("root");
const leaf = new Tab("leaf");
root.add(leaf).show();
console.log(root.open, leaf.open, leaf.parent === root, leaf.parent?.open, leaf.root() === root);
leaf.self.show().add(new Tab("deep"));
console.log(leaf.open, leaf.kids[0]?.value, leaf.kids[0]?.up === leaf, leaf.up?.show().value, leaf.first() === leaf);
root.kids[0]?.show();
console.log(root.kids.length, root.kids[0] === leaf);
