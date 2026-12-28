# Members added to a built-in's prototype

```ts
declare global { interface Array<T> { last(): T | undefined } }
Array.prototype.last = function () { return this[this.length - 1]; };
xs.last();
```

becomes what one would write by hand, a function that takes the array:

```rust
fn array_last<T: ..>(receiver: SmeltList<T>) -> Option<T> { .. }
array_last(xs)
```

The checker says which interface declares the `last` of `xs`, so a class of the program with a method of that name keeps
its own. A type the function does not state comes from the interface. `crates/smelt-frontend-ts/src/prototype_members.rs`
does this before anything is lowered, and a program without such an assignment is not looked at.

## What counts as an assignment

`X.prototype.m = f`, `??=` and `||=`, `Object.defineProperty` with a value or a getter, `Object.defineProperties` and
`Object.assign(X.prototype, { .. })` with an object literal, and each of them under `if (!X.prototype.m)`, `if (typeof X.prototype.m !== "function")` or `if (!("m" in X.prototype))`.

A member of a built-in that is there already is replaced for every call that the checker resolves to it. Its function
takes the types the library declares, where that is one signature.

A member that has several assignments, that is deleted, or whose function uses the locals around it, `arguments` or
`yield` is not a function of its own. It is a property of the prototype object, and its uses read it there without a type.

## Before the assignment ran

Node throws `TypeError: xs.last is not a function`. A call that can run that early asks first, and throws the same error,
which can be caught. `typeof Array.prototype.last`, `"last" in []` and `!Array.prototype.last` read the same mark. A call
that always runs later has no check: [`antt-proofs.md`](antt-proofs.md), `Installed`.

## Values without a type

`(xs as any).last()` finds the member on the prototype object, and so does every object for a member of
`Object.prototype`. `for..in` lists an assigned member, and a defined one only if it is `enumerable`. `JSON.stringify`
calls an added `toJSON`. The runtime has the code for this only in programs that need it.

## Not covered

- A write through another name (`const P = Array.prototype; P.last = ..`), which is an error of the build.
- The check comes before the arguments are evaluated. Node evaluates them first.
- A getter that is not installed yet gives `undefined` where its type says it can, and else throws `x.first is undefined`.
- Other than `toJSON`, what a built-in calls by itself is still its own: a replaced `toString` in a template, a replaced
  `push` inside `splice`.
- The function read before it is replaced (`const old = String.prototype.trim`) is the built-in's for arrays, strings and
  numbers. For other built-ins that read is an error of the build.
