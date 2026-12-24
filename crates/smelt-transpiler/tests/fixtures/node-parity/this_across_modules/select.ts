import { Query } from "./query.ts";
export class Select extends Query {
  rows = 0;
  limit(rows: number): this { this.rows = rows; return this; }
}
export const shared = new Select().where("shared").limit(7);
