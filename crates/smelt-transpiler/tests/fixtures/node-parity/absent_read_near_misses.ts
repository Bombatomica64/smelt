// Reads of a module binding that is `undefined` for a while, none of which
// Smelt refuses: each either runs after the binding is assigned or is read at
// a type that admits `undefined`.
let assignedFirst: number;
assignedFirst = 3;
function readAssignedFirst(): number { return assignedFirst; }
console.log(readAssignedFirst());

let assignedBeforeCall: string;
function readAssignedBeforeCall(): string { return assignedBeforeCall; }
assignedBeforeCall = "set";
console.log(readAssignedBeforeCall());

function readOptional(): number | undefined { return optionalVar; }
console.log(readOptional());
var optionalVar: number | undefined = 5;
console.log(readOptional());

function show(): void { console.log(hoisted, typeof hoisted, hoisted === undefined, hoisted + 1); }
show();
var hoisted = 5;
show();
