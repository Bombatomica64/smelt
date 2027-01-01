// The program holds no string, so it has no type for one either.
const sizes = [1, 2];
const copy = structuredClone(sizes);
copy.push(3);
console.log(sizes.length, copy.length, copy[0] === sizes[0]);
