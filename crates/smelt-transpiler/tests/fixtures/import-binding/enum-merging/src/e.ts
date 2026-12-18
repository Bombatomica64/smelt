// Two declarations of one exported enum are one object: the second continues
// the first, and its initializers read the first's members.
export enum E { A }
export enum E { B = 1, C = B + 1, D = A + 5 }
