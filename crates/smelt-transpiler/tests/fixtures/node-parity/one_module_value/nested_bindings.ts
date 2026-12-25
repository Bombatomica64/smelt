const inner = { v: [1] };
const outer = { inner, again: inner, fn: function () { return inner; } };
function viaOuter() { return outer.inner; }
viaOuter().v.push(2);
outer.again.v.push(3);
outer.fn().v.push(4);
console.log(inner.v.length, viaOuter() === inner, outer.inner === outer.again, outer.fn() === inner);
const list = [inner, inner];
function firstOf() { return list[0]; }
firstOf().v.push(5);
console.log(inner.v.length, firstOf() === list[1], firstOf() === inner);
