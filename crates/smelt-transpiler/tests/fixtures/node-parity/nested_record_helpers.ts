// A record nested four deep, rebuilt from an erased value at one boundary.
interface Leaf {
  value: number;
  label: string;
}
interface Branch {
  leaf: Leaf;
  weight: number;
}
interface Trunk {
  left: Branch;
  right: Branch;
}
interface Tree {
  trunk: Trunk;
  name: string;
}

function describe(tree: Tree): string {
  const { left, right } = tree.trunk;
  return `${tree.name}: ${left.leaf.label}=${left.leaf.value * left.weight}, ${right.leaf.label}=${right.leaf.value * right.weight}`;
}

const raw: unknown = JSON.parse(
  '{"name":"oak","trunk":{"left":{"leaf":{"value":2,"label":"a"},"weight":3},"right":{"leaf":{"value":5,"label":"b"},"weight":7}}}',
);
console.log(describe(raw as Tree));
const again: unknown = { name: "elm", trunk: { left: { leaf: { value: 1, label: "c" }, weight: 1 }, right: { leaf: { value: 4, label: "d" }, weight: 2 } } };
console.log(describe(again as Tree));
