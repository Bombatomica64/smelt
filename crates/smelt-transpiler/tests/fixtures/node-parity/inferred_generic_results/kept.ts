// An object that is changed after it was stored, or by a function of its own.
function setter<A>(start: A) {
  const box = {
    value: start,
    set: (next: A) => {
      box.value = next;
    },
  };
  return box;
}
const a = setter("a");
const same = a;
a.set("z");
console.log(same.value, a.value, same === a);
const kept: unknown[] = [];
function pushed<A>(start: A) {
  const made = { value: start, count: 0 };
  kept.push(made);
  return made;
}
const b = pushed("p");
b.count = 5;
b.value = "q";
console.log(JSON.stringify(kept), kept[0] === b);
function lists<A>(start: A) {
  const box = {
    items: [start],
    put: (next: A) => {
      box.items = [next];
    },
  };
  return box;
}
const c = lists("l");
c.put("m");
console.log(c.items.join(), c.items.length);
function held<A>(start: A[]) {
  const made = { list: start, count: 0 };
  kept.push(made);
  return made;
}
const d = held(["x"]);
d.count = 7;
d.list = ["y"];
console.log(JSON.stringify(kept[1]), kept[1] === d);
function grown<A>(start: A) {
  const made = { all: [start], hits: 0 };
  const grow = (next: A) => {
    made.hits++;
    made.all = [...made.all, next];
  };
  return { made, grow };
}
const e = grown(1);
e.grow(2);
e.grow(3);
console.log(e.made.hits, e.made.all.join());
function later<A>(start: A) {
  const state = { value: start, seen: 0 };
  setTimeout(() => {
    state.seen = 3;
  }, 0);
  return state;
}
const f = later(true);
setTimeout(() => console.log(f.seen, f.value), 5);
function back<A>(start: A) {
  const made = { value: start, me: () => made.value };
  return made;
}
const g = back("g");
g.value = "h";
console.log(g.me());
function other<A, B>(first: A, second: B) {
  const made = { first, second };
  const again = made;
  again.first = first;
  kept.push(again);
  return made;
}
const h = other({ n: 1 }, [2]);
h.first.n = 9;
h.second.push(3);
console.log(JSON.stringify(kept[2]), kept[2] === h);
function maybe<A>(start: A, yes: boolean) {
  const made = { value: start, list: [start] };
  if (!yes) return null;
  kept.push(made);
  return made;
}
const i = maybe("m", true);
if (i) {
  i.value = "n";
  i.list.push("o");
}
console.log(JSON.stringify(kept[3]), maybe(1, false));
export {};
