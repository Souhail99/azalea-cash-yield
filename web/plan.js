// Pure calculations, shared by the page and its tests. Amounts are BigInt, with 7 decimals.

export const UNIT = 10_000_000n;
export const INTERVALS = [
  { seconds: 60, every: "every minute" },
  { seconds: 3600, every: "every hour" },
  { seconds: 86400, every: "every day" },
  { seconds: 604800, every: "every week" },
];

/** "5.25" becomes 52500000n. Returns null for anything that is not a plain positive number. */
export function toUnits(text) {
  const m = /^(\d{1,9})(?:[.,](\d{0,7}))?$/.exec(String(text).trim());
  if (!m) return null;
  const units = BigInt(m[1]) * UNIT + BigInt((m[2] ?? "").padEnd(7, "0") || "0");
  return units > 0n ? units : null;
}

/** 52500000n becomes "5.25". `digits` sets how many decimals are always shown. */
export function format(units, digits = 0) {
  const sign = units < 0n ? "-" : "";
  const abs = units < 0n ? -units : units;
  const whole = (abs / UNIT).toString().replace(/\B(?=(\d{3})+$)/g, ",");
  let decimals = (abs % UNIT).toString().padStart(7, "0");
  while (decimals.length > digits && decimals.endsWith("0")) decimals = decimals.slice(0, -1);
  return sign + whole + (decimals ? `.${decimals}` : "");
}

/** What a new plan costs, and where the money goes on day one. */
export function costs({ amount, orders, lend, feeBps }) {
  const budget = amount * BigInt(orders);
  const fee = (budget * BigInt(feeBps)) / 10_000n;
  const lent = lend ? budget - amount : 0n;
  return { budget, fee, total: budget + fee, now: amount, lent };
}

export function every(seconds) {
  return INTERVALS.find((i) => i.seconds === Number(seconds))?.every ?? `every ${Math.round(Number(seconds) / 60)} minutes`;
}

/** Everything the page shows about one plan. `value` is the contract's current_value. */
export function describe(plan, value, now) {
  const left = plan.orders_total - plan.orders_done;
  const lentOrders = plan.vault ? Math.max(0, left - (plan.idle > 0n ? 1 : 0)) : 0;
  // The part of `value` that is budget. The rest is interest not yet in an order.
  const principal = plan.active ? plan.idle + plan.amount_per_order * BigInt(lentOrders) : 0n;
  const interest = plan.yield_earned + (plan.active && lentOrders > 0 ? value - principal : 0n);
  const wait = Number(plan.next_order_at) - now;
  let status = "running";
  if (!plan.active) status = left === 0 ? "finished" : "stopped";
  return {
    status,
    left,
    lentOrders,
    waiting: plan.active ? value : 0n,
    // One or two units can be lost to rounding before the first interest arrives.
    interest: interest > 0n ? interest : 0n,
    wait,
    late: plan.active && wait < -90,
    stones: Array.from({ length: plan.orders_total }, (_, i) => {
      if (i < plan.orders_done) return "done";
      if (!plan.active) return "returned";
      if (i === plan.orders_done && lentOrders < left) return "next";
      return lentOrders > 0 ? "lent" : "idle";
    }),
  };
}

/** 1798394000 becomes "Sun, Dec 27, 7:13 PM", in the reader's time zone. The month in words avoids 12/01 or 01/12. */
export function when(seconds, { zone = false, timeZone } = {}) {
  return new Intl.DateTimeFormat("en-US", {
    weekday: "short", month: "short", day: "numeric", hour: "numeric", minute: "2-digit",
    timeZoneName: zone ? "short" : undefined, timeZone,
  }).format(new Date(Number(seconds) * 1000));
}

export function countdown(seconds) {
  if (seconds <= 0) return "any moment now";
  if (seconds < 3600) return `in ${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;
  if (seconds < 172800) return `in ${Math.round(seconds / 3600)} hours`;
  return `in ${Math.round(seconds / 86400)} days`;
}
