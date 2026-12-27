// No type is imported: each reaches this module with a value of it.
import * as model from "./model.ts";
import { partition } from "./part.ts";

const orders = model.orders();
const lines = model.lines();
const boxes = model.boxes();
const [order] = partition(orders, x => x.ok);
const [line] = partition(lines, x => x.ok);
const [box, other] = partition(boxes, x => x.ok);
order[0].id = 7;
line[0].sku = "z";
box[0].n = 40;
console.log(orders[0].id, lines[0].sku, boxes[0].twice(), other[0].twice());
console.log(order[0] === orders[0], line[0] === lines[0], box[0] === boxes[0]);

const parcels = model.parcels();
const shop = model.shop();
const deep = model.deep();
const [parcel] = partition(parcels, model.isLight);
const [sold] = partition(shop, x => x.ok);
const [low] = partition(deep, x => x.ok);
parcel[0].weight = 1;
sold[0].sku = "S";
low[0].n = 9;
console.log(parcels[0].weight, shop[0].sku, deep[0].n);

const entries = model.entries();
const pairs = model.pairs();
const [on, off] = partition(entries, x => x.status === "on");
const [good] = partition(pairs, x => x.ok);
const [day] = partition(entries.map(x => x.when), x => x === model.Mode.Day);
const [inner] = partition(entries.map(x => x.pair), x => x.second > 1);
on[0].pair.first = "P";
good[0].second.second = 50;
inner[0].first = "Q";
console.log(entries[0].pair.first, entries[1].pair.first, pairs[0].second.second, day.join(), off.length);
console.log(on[0] === entries[0], good[0] === pairs[0], inner[0] === entries[1].pair);

const shapes = model.shapes();
const [circles, rest] = partition(shapes, model.isCircle);
circles[0].r = 11;
const first = shapes[0];
console.log(first.kind === "circle" ? first.r : -1, rest.length);
