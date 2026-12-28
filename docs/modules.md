# When a module is evaluated

A TypeScript module is evaluated once: its imports first, in source order, then its own statements. The generated
program calls each module's statements in that order at start, and most programs need nothing more.

## Modules code asks for

`import("./m")` with a literal specifier evaluates `./m` when code asks for it, and so does
`import x = require("./m")` where it stands after code that runs. Each module that can be reached that way has a
`SmeltModule` in the generated crate (`crates/smelt-runtime/src/runtime/module_state.rs`), which says how far it is:
not started, running, waiting, done, or failed with its error. The start of the program asks for the same state.
A program that asks for no module has none of this.

| | |
| --- | --- |
| The module was evaluated already, by a static import or an earlier request | it is not evaluated again |
| It imports modules that were not evaluated | they are evaluated first, in Node's order, and only then |
| It is running, in an import cycle | the cycle goes on without it, and reading what it has not initialized throws a `ReferenceError` |
| It awaits at top level | whoever asks for it waits for the same evaluation |
| It throws | every importer, now and later, gets the same error object, and it is not run again |
| It imports the program's entry, which awaits it | the program ends with code 13, as in Node |

**Order.** The module runs after the code that runs when it is asked for. How many microtasks later is not promised:
Node's own number depends on how it loads the file.

A module that awaits at top level can be imported by a statement too, when the program has one entry. With several
entries it is still a build error, because each is started by a call that does not wait.

## The namespace

A module has one namespace object, so a member of it is read straight off the module, wherever the object came from:

```ts
const m = await import("./shapes");
new m.Circle(2);                                   // Circle::new(2.0)
import("./shapes").then(({ area }) => area(3));    // area(3.0)
function twice(s: typeof import("./shapes")) { return s.count * 2; }   // the module's `count`, as it is now
```

That covers classes, generic functions and a reassigned `export let`. The object that is handed around is a struct
without fields, `ShapesModule`.

Where the object itself is used (`Object.keys(m)`, `{ ...m }`, `"a" in m`, an argument of another type), it is a struct
of the exports. A promise, a function or a collection that holds the namespace can go where one of another type is
wanted too:

```ts
const pages: Record<string, () => Promise<Page>> = { home: () => import("./home") };
```

Then `HomeModule` has the exports as its fields, and the promise gives it once the module is evaluated. There is one
object per module here as well: two requests give values that are `===`, and a write inside an export is seen through
each. A class and a generic function are erased fields of it. A module with a reassigned `export let` is refused as such
a value, because a field would not see the binding change.

`import("./m").Shape` as a type is that type, and does not evaluate the module.

## Not covered

- `import(name)` with a specifier that is not a literal is refused.
- `import(..)` of a module that Node would not find either gives a promise rejected with Node's error
  (`code: "ERR_MODULE_NOT_FOUND"`), so `try { await import("./optional") } catch {}` goes on without it. The paths in the
  message start at the manifest's directory and not at the root, and the error has no `url`.
- `import(..)` of a module that exists and that Smelt does not have (an installed package that is no source, `node:fs`)
  is an error of the build: to go on without it would be wrong.
- `import("node:path")`, and any other built-in module Smelt has, gives what a static import of it gives. Its namespace
  cannot go where a value of another type is wanted.
- Reading the name of a late `import x = require(..)` before that statement throws a `ReferenceError` only while the
  module is not evaluated, and never for a function.
- Several modules of an import cycle that awaits: one that is imported again meanwhile waits for itself only, not for
  the whole cycle.
- A module handed on as a value of another type is refused when it exports a namespace (`export * as ns`) that holds a
  class, a generic function or another namespace.
- The object of a namespace is built where it is first used. Used as a value inside an import cycle before the module
  has run, it keeps what a `let` export held then.
- The object that a late `import x = require(..)` gives lacks the `__esModule` that Node adds for a default export.
