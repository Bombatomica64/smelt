// A dictionary a generator of an untyped function yields is the object the
// function holds. Alone in its program: any other such flow would make every
// dictionary shared.

type Handler<F> = { on: F };
type Each = () => Generator<Record<string, number>>;

const store: Record<string, number> = { n: 1 };

function visit(handler: Handler<Each>): void {
  for (const each of handler.on()) each.visited = 1;
}

visit({
  on: function* () {
    yield store;
  },
});
console.log(JSON.stringify(store));
