// A `forEach` callback that leaves early: what the test of an `if` says holds for the rest of the callback, and no longer.
type RouteData = { name: string; isMiddleware: boolean };
type Route = { method: string; path: string; handlers: string[] };
function show(all: Route[], verbose: boolean) {
  const lines: string[] = [];
  const routeData: Record<string, RouteData[]> = {};
  all
    .map((route) => {
      const key = `${route.method}-${route.path}`;
      routeData[key] ||= [];
      if (routeData[key].length > 0) {
        return;
      }
      for (const name of route.handlers) {
        routeData[key].push({ name, isMiddleware: name.startsWith("m") });
      }
      return { method: route.method, path: route.path, routes: routeData[key] };
    })
    .forEach((data) => {
      if (!data) {
        lines.push("none");
        return;
      }
      const { method, path, routes } = data;
      lines.push(`${method} ${path} ${routes.length}`);
      if (!verbose) {
        return;
      }
      routes.forEach(({ name }) => {
        lines.push("  " + name);
      });
    });
  return lines;
}
const routes = [
  { method: "GET", path: "/", handlers: ["a", "m1"] },
  { method: "GET", path: "/", handlers: [] },
  { method: "POST", path: "/x", handlers: ["b"] },
];
console.log(show(routes, true).join("|"));
console.log(show(routes, false).join("|"));
type Row = { name: string; tags: string[] };
const other: (Row | undefined)[] = [
  undefined,
  { name: "a", tags: ["x", "y"] },
  { name: "b", tags: [] },
];
function outer(data: Row | undefined, given: (Row | undefined)[]): string {
  const out: string[] = [];
  given.forEach((row) => {
    if (!data) {
      out.push("no data");
      return;
    }
    if (row === undefined) {
      return;
    }
    out.push(data.name + row.name);
    if (row.tags.length === 0) {
      throw new Error("empty " + row.name);
    }
    row.tags.forEach((tag, at) => {
      if (at === 0) {
        return;
      }
      out.push(tag);
    });
  });
  return out.join(",") + (data === undefined ? "|none" : "|" + data.name);
}
for (const d of [undefined, { name: "d", tags: [] }]) {
  try {
    console.log(outer(d, other));
  } catch (error) {
    console.log((error as Error).message);
  }
  console.log(outer(d, []), outer(d, [undefined]));
}
const marks = new Map<string, number | null>([
  ["a", 1],
  ["b", null],
  ["c", 3],
]);
marks.forEach((value, key) => {
  if (value === null) {
    return;
  }
  console.log(key, value + 1);
});
const kinds: ({ kind: "n"; n: number } | { kind: "s"; s: string })[] = [
  { kind: "n", n: 1 },
  { kind: "s", s: "q" },
];
kinds.forEach((k) => {
  if (k.kind === "n") {
    console.log(k.n + 1);
    return;
  }
  console.log(k.s.toUpperCase());
});
function last(xs: string[]): string | null {
  let found: string | null = null;
  xs.forEach((x) => {
    found = x;
  });
  console.log(found === null, found == null);
  return found;
}
console.log(last([]), last(["a", "b"]));
function block(xs: string[]): string {
  let found: string | undefined;
  xs.forEach((x) => {
    if (x === "skip") {
      return;
    }
    if (!found) {
      found = x;
      return;
    }
    found = found + x;
  });
  return found === undefined ? "none" : found;
}
console.log(block([]), block(["skip", "a", "b"]));
function clear(xs: string[], start: string | null): string {
  let held: string | null = start;
  if (held === null) {
    held = "start";
  }
  xs.forEach((x) => {
    if (x === "") {
      held = null;
      return;
    }
  });
  return held === null ? "cleared" : held;
}
console.log(clear([], null), clear([""], "x"), clear(["a"], "x"));
function concise(xs: string[]): string {
  let held: string | null = "first";
  xs.forEach((x) => (held = x === "" ? null : x));
  return held === null ? "cleared" : held;
}
console.log(concise([]), concise([""]), concise(["a"]));
{
  const rows = ["a", "b"].map((m) => {
    if (m === "b") {
      return;
    }
    return { m, list: [m] };
  });
  rows.forEach((data) => {
    if (!data) {
      return;
    }
    const { list } = data;
    list.forEach((n) => {
      console.log(n);
    });
  });
}
{
  ["a", "b"]
    .map((m) => {
      if (m === "b") {
        return;
      }
      return { m, list: [m] };
    })
    .forEach((data) => {
      if (!data) {
        return;
      }
      const { list } = data;
      list.forEach((n) => {
        console.log(n);
      });
    });
}
{
  ["a", "b"]
    .map((m) => {
      if (m === "b") {
        return undefined;
      }
      return { m, list: [m] };
    })
    .forEach((data) => {
      if (!data) {
        return;
      }
      const { list } = data;
      list.forEach((n) => {
        console.log(n);
      });
    });
}
{
  const d: Record<string, string[]> = { a: ["x"] };
  ["a", "b"]
    .map((m): { m: string; list: string[] } | undefined => {
      if (m === "b") {
        return;
      }
      return { m, list: d[m] };
    })
    .forEach((data) => {
      if (!data) {
        return;
      }
      const { list } = data;
      list.forEach((n) => {
        console.log(n);
      });
    });
}
