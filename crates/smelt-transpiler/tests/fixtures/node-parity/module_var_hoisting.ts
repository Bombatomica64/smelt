// Top-level `var`, and non-literal unannotated `let`/`var`, read from functions.
var top = 5;
let pick = Date.now() > 0 ? 5 : 6;
var pickVar = Date.now() > 0 ? "yes" : "no";
function readTop(): string { return top + ":" + pick + ":" + pickVar; }
console.log(readTop());

// A `var` nested in blocks is one module binding.
const ready = Date.now() > 0;
if (ready) { var fromIf = 1; } else { var fromIf = 2; var fromElse = "never"; }
function readIf(): number { return fromIf; }
console.log(readIf());

for (var i = 0; i < 3; i++) { }
function readLoop(): number { return i * 10; }
console.log(readLoop(), i);

let n = 0;
while (n < 2) { var lastSeen = n; n++; }
try { var tried = "try"; } catch (e) { var caught = "catch"; }
switch (n) { case 2: { var switched = "two"; break; } default: var switched2 = "other"; }
outer: { var labeled = 7; break outer; }
function readMany(): string { return lastSeen + " " + tried + " " + switched + " " + labeled; }
console.log(readMany());

// A nested `var` re-declaring a top-level `var` assigns the same binding.
var shared = 1;
if (ready) { var shared = 2; }
function readShared(): number { return shared; }
console.log(readShared(), shared);

// Several declarators, and an annotation.
{ var first = 1, second = "two"; var list: number[] = [1, 2]; }
function readPair(): string { list.push(3); return first + second + list.length; }
console.log(readPair(), list.length);

// A class method, and a function writing the binding.
{ var counter = 10; }
class Reader { read(): number { return counter; } }
function bump(): void { counter += 1; }
bump();
console.log(new Reader().read(), counter);

// Near misses: a block `var` only the module body and a closure read, and
// a function's own block `var`.
{ var local = "body"; }
const viaArrow = (): string => local + "!";
console.log(local, viaArrow());
function own(): number { { var inner = 3; } return inner * 2; }
console.log(own());
