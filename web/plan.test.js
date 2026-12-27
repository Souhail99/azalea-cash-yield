// node --test web/
import assert from "node:assert/strict";
import test from "node:test";
import { costs, countdown, describe, format, toUnits, UNIT, when } from "./plan.js";

const plan = (changes) => ({
  active: true, orders_total: 4, orders_done: 1, amount_per_order: 5n * UNIT, idle: 0n, shares: 15n * UNIT,
  vault: "C", yield_earned: 0n, next_order_at: 1_000n, ...changes,
});

test("amounts are read and written without floating point", () => {
  assert.equal(toUnits("5"), 50_000_000n);
  assert.equal(toUnits("0.0000001"), 1n);
  assert.equal(toUnits("5,25"), 52_500_000n);
  for (const bad of ["", "0", "-1", "abc", "1e3", "1.12345678"]) assert.equal(toUnits(bad), null, bad);
  assert.equal(format(52_500_000n), "5.25");
  assert.equal(format(12_345n * UNIT, 2), "12,345.00");
  assert.equal(format(29n, 7), "0.0000029");
  assert.equal(format(-15_000_000n), "-1.5");
});

test("only the first order is not lent", () => {
  assert.deepEqual(costs({ amount: 5n * UNIT, orders: 4, lend: true, feeBps: 10 }),
    { budget: 20n * UNIT, fee: 200_000n, total: 200_200_000n, now: 5n * UNIT, lent: 15n * UNIT });
  assert.equal(costs({ amount: 5n * UNIT, orders: 4, lend: false, feeBps: 10 }).lent, 0n);
});

test("interest counts what was realised and what is still in the vault", () => {
  const d = describe(plan({ yield_earned: 4n }), 15n * UNIT + 29n, 900);
  assert.equal(d.interest, 33n);
  assert.deepEqual(d.stones, ["done", "lent", "lent", "lent"]);
  assert.equal(d.late, false);
});

test("a new plan has its first order ready and the others lent", () => {
  const d = describe(plan({ orders_done: 0, idle: 5n * UNIT }), 20n * UNIT - 1n, 1_200);
  assert.deepEqual(d.stones, ["next", "lent", "lent", "lent"]);
  assert.equal(d.interest, 0n);
  assert.equal(d.late, true);
});

test("plans that ended", () => {
  const stopped = describe(plan({ active: false, shares: 0n, yield_earned: 7n }), 0n, 900);
  assert.equal(stopped.status, "stopped");
  assert.equal(stopped.interest, 7n);
  assert.deepEqual(stopped.stones, ["done", "returned", "returned", "returned"]);
  assert.equal(describe(plan({ active: false, orders_done: 4 }), 0n, 900).status, "finished");
});

test("a plan without lending shows no interest", () => {
  const d = describe(plan({ vault: undefined, shares: 0n, idle: 15n * UNIT }), 15n * UNIT, 900);
  assert.equal(d.interest, 0n);
  assert.deepEqual(d.stones, ["done", "next", "idle", "idle"]);
});

test("dates name the day and the month", () => {
  const text = (options) => when(1_798_394_400n, options).replace(/\s/g, " ");
  assert.equal(text({ timeZone: "UTC" }), "Sun, Dec 27, 6:00 PM");
  assert.equal(text({ timeZone: "America/New_York", zone: true }), "Sun, Dec 27, 1:00 PM EST");
});

test("countdown", () => {
  assert.equal(countdown(-3), "any moment now");
  assert.equal(countdown(65), "in 1:05");
  assert.equal(countdown(7200), "in 2 hours");
});
