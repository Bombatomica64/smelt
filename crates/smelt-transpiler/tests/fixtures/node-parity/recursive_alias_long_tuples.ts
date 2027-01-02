// A chain of tuples 200,000 links long is built, walked and freed.
type Link = [number, Link] | null;
function chain(size: number): Link {
  let link: Link = null;
  for (let i = 0; i < size; i++) link = [i, link];
  return link;
}
function length(link: Link): number {
  let n = 0;
  for (let at = link; at !== null; at = at[1]) n++;
  return n;
}
console.log(length(chain(200_000)));
let long = chain(200_000);
console.log(long?.[0], length(long));
long = null;
console.log(length(long));

const kept = chain(200_000);
console.log(length(kept), kept?.[0]);
