import {
  deployment, explain, EXPLORER, forgetTestWallet, getTestMoney, historyOf, leaveInShares, plansOf, startPlan, stopPlan,
  testWallet, Unconfirmed, usdcBalance, varialWallet,
} from "./chain.js";
import { costs, countdown, describe, every, format, toUnits, UNIT, when } from "./plan.js";

const FEE_BPS = deployment?.feeBps ?? 10;
const MAX_ORDERS = 50;
const REFRESH_MS = 10_000;

const $ = (id) => document.getElementById(id);
const state = {
  wallet: null,
  balance: null, // USDC units; null: no USDC account yet
  plans: null, // null: not loaded
  history: new Map(), // plan id -> { started, ended, orders }
  busy: null, // what is happening, in words
  notice: null, // { bad, text, hash }
  loadError: false,
};

/** Small element builder. Text is always inserted as text, never as HTML. */
function h(tag, props = {}, ...children) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(props)) {
    if (name.startsWith("on")) element.addEventListener(name.slice(2), value);
    else if (name === "class") element.className = value;
    else if (typeof value === "boolean") element[name] = value;
    else if (value != null) element.setAttribute(name, value);
  }
  element.append(...children.flat().filter((c) => c != null && c !== false));
  return element;
}
const link = (href, text) => h("a", { href, target: "_blank", rel: "noopener noreferrer" }, text);
const txLink = (hash, text = "See the transaction") => link(`${EXPLORER}/tx/${hash}`, text);
const short = (address) => `${address.slice(0, 4)}…${address.slice(-4)}`;

// ---- the sand ----

const SVG = "http://www.w3.org/2000/svg";
function svg(tag, attributes) {
  const element = document.createElementNS(SVG, tag);
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  return element;
}

/** One stone per order, from the first to the last. */
function sand(stones, label, width = 600) {
  const perRow = Math.min(stones.length, 10);
  const rows = Math.ceil(stones.length / 10);
  const row = rows === 1 ? 118 : 74;
  const height = rows * row;
  const step = width / perRow;
  const size = Math.min(13, step / 4.6, row / 5);
  const picture = svg("svg", { viewBox: `0 0 ${width} ${height}`, role: "img", "aria-label": label });
  for (let y = 7; y < height; y += 9) picture.append(svg("line", { class: "line", x1: 0, x2: width, y1: y, y2: y }));
  stones.forEach((kind, i) => {
    const cx = step * (i % 10) + step / 2;
    const cy = row * Math.floor(i / 10) + row / 2;
    const reach = kind === "lent" ? 3 : kind === "returned" ? 0 : 1;
    const gap = Math.min(size * 0.62, (step / 2 - size - 1) / 3);
    picture.append(svg("circle", { cx, cy, r: size + gap * (reach + 0.5), fill: "var(--sand)" })); // hides the straight lines
    for (let ring = 1; ring <= reach; ring++) picture.append(svg("circle", { class: "rake", cx, cy, r: size + gap * ring }));
    picture.append(svg("ellipse", { class: kind === "idle" ? "stone" : kind, cx, cy, rx: size, ry: size * 0.88 }));
  });
  return h("div", { class: "sand" }, picture);
}

function key(stones) {
  const names = [["done", "bought", "--matcha"], ["next", "next order", "--ink"], ["lent", "lent, earning interest", "--muted"], ["idle", "waiting", "--rake"]];
  return h("p", { class: "key" }, names.filter(([kind]) => stones.includes(kind))
    .map(([, name, colour]) => h("span", { style: `--dot: var(${colour})` }, name)));
}

// ---- form ----

function readForm() {
  const amount = toUnits($("amount").value);
  const orders = /^\d{1,3}$/.test($("orders").value.trim()) ? Number($("orders").value) : 0;
  const badAmount = amount === null || amount < UNIT;
  const badOrders = orders < 1 || orders > MAX_ORDERS;
  $("amount").setAttribute("aria-invalid", badAmount);
  $("orders").setAttribute("aria-invalid", badOrders);
  const problem = badAmount ? "Each order must be at least 1 USDC." : badOrders ? `Choose between 1 and ${MAX_ORDERS} orders.` : null;
  return { amount, orders, seconds: Number($("every").value), lend: $("lend").checked, problem };
}

function drawPreview() {
  const form = readForm();
  if (form.problem) return $("preview").replaceChildren(h("p", { class: "note bad" }, form.problem));
  const c = costs({ ...form, feeBps: FEE_BPS });
  const stones = Array.from({ length: form.orders }, (_, i) => (i === 0 ? "next" : form.lend ? "lent" : "idle"));
  const line = (name, value, total) => [h("dt", { class: total ? "total" : "" }, name), h("dd", { class: total ? "total" : "" }, `${format(value)} USDC`)];
  $("preview").replaceChildren(
    sand(stones, `${form.orders} orders. The first runs now, ${form.lend ? "the others are lent" : "the others wait"}.`),
    key(stones),
    h("dl", { class: "sums" },
      line("First order, right away", c.now),
      form.lend && c.lent > 0n ? line("Lent until each order needs it", c.lent) : null,
      line(`Azalea fee, once (${FEE_BPS / 100}%)`, c.fee),
      line("You pay", c.total, true)),
  );
}

function drawAction() {
  const form = readForm();
  const box = $("action");
  const primary = (text, onclick, disabled = false) =>
    h("button", { type: "button", class: "primary", disabled: disabled || !!state.busy, onclick }, state.busy ?? text);
  const parts = [];
  if (!deployment) {
    parts.push(h("p", { class: "note bad" }, "No contract yet. Run python3 tools/deploy.py, then reload this page."));
  } else if (!state.wallet) {
    parts.push(
      primary("Try with a test wallet", connectTest),
      h("p", { class: "after" }, "No extension needed. Or ", h("button", { type: "button", class: "text", disabled: !!state.busy, onclick: connectVarial }, "connect Varial"), " (formerly Freighter)."));
  } else {
    const total = form.problem ? 0n : costs({ ...form, feeBps: FEE_BPS }).total;
    if (state.balance === null) {
      parts.push(primary("Get free test money", fund));
    } else if (total > state.balance) {
      parts.push(primary("Start my plan", null, true),
        h("p", { class: "after" }, `You have ${format(state.balance, 2)} test USDC. Choose a smaller plan.`));
    } else {
      parts.push(primary("Start my plan", start, !!form.problem));
    }
  }
  if (state.notice) {
    const { bad, text, hash } = state.notice;
    parts.push(h("p", { class: bad ? "note bad" : "note", role: bad ? "alert" : "status" }, text, hash ? " " : null, hash ? txLink(hash) : null));
  }
  box.replaceChildren(...parts);
}

function drawWallet() {
  if (!state.wallet) return $("wallet").replaceChildren();
  $("wallet").replaceChildren(
    h("span", {}, state.wallet.kind === "test" ? "Test wallet " : "Varial ", link(`${EXPLORER}/account/${state.wallet.address}`, short(state.wallet.address))),
    state.balance === null ? "" : h("span", {}, `${format(state.balance, 2)} USDC`),
    h("button", { type: "button", class: "text", disabled: !!state.busy, onclick: disconnect }, state.wallet.kind === "test" ? "Forget it" : "Disconnect"));
}

// ---- plans ----

const now = () => Date.now() / 1000;

function drawPlans() {
  const box = $("plans");
  if (!state.wallet) return box.replaceChildren(h("p", { class: "empty" }, "Your plans show up here once you have a wallet."));
  const parts = [];
  if (state.loadError) parts.push(h("p", { class: "note bad", role: "alert" }, "We can't read your plans right now. They are safe in the contract. We try again every 10 seconds."));
  if (state.plans === null && !state.loadError) parts.push(h("p", { class: "empty" }, "Reading your plans…"));
  if (state.plans?.length === 0) parts.push(h("p", { class: "empty" }, "No plan yet. Start one above: with an order every minute, you see the first interest in about a minute."));
  parts.push(...(state.plans ?? []).map(planCard));
  // Keep "details" open across refreshes.
  const open = new Set([...box.querySelectorAll("details[open]")].map((d) => d.dataset.plan));
  box.replaceChildren(...parts);
  for (const details of box.querySelectorAll("details")) details.open = open.has(details.dataset.plan);
}

function planCard({ id, plan, value }) {
  const d = describe(plan, value, now());
  const { started, ended, orders } = state.history.get(String(id)) ?? { orders: [] };
  const status = { running: "Running", stopped: "Stopped", finished: "Finished" }[d.status];
  const figure = (name, text, kind) => h("div", { class: kind ?? "" }, h("dt", {}, name), h("dd", {}, text));
  return h("article", { class: "panel plan" },
    h("div", { class: "plan-head" },
      h("h3", {}, `${format(plan.amount_per_order)} USDC into XLM, ${every(plan.interval_seconds)}`),
      h("span", {}, `${status}, ${plan.orders_done} of ${plan.orders_total} orders done`)),
    started ? h("p", { class: "when" }, `Started ${when(started, { zone: true })}`, ended ? `. Stopped ${when(ended)}` : null) : null,
    sand(d.stones, `${plan.orders_done} orders done, ${d.lentOrders} lent`, innerWidth > 900 ? 1100 : 600),
    key(d.stones),
    h("dl", { class: "figures" },
      plan.vault ? figure("Interest earned", `${format(d.interest, 7)} USDC`, "interest") : null,
      plan.active ? figure("Budget still waiting", `${format(d.waiting, 2)} USDC`) : null,
      plan.active ? figure("Next order", [
        h("span", { "data-next": String(plan.next_order_at) }, countdown(d.wait)),
        h("span", { class: "when" }, when(plan.next_order_at))]) : null),
    d.late ? h("p", { class: "note bad" }, "This order is late. The keeper may be offline, or the exchange price moved too much. The budget hasn't moved, and you can stop the plan.") : null,
    orders.length ? h("ul", { class: "orders" }, orders.map((o) => h("li", {},
      h("span", {}, `Order ${o.number}: ${format(o.amount_in)} USDC bought ${format(o.amount_out, 2)} XLM`),
      o.at ? h("span", { class: "when" }, when(o.at)) : null, txLink(o.hash)))) : null,
    plan.active ? h("div", { class: "actions" },
      h("button", { type: "button", class: "quiet", disabled: !!state.busy, onclick: () => stop(id) }, "Stop and get my budget back"),
      plan.shares > 0n ? h("details", { "data-plan": String(id) },
        h("summary", {}, "If Blend has no cash"),
        h("p", {}, "When every dollar in the pool is borrowed, the budget can't be paid back at once. You can stop the plan and take the vault shares instead. They keep earning, and you redeem them later without Azalea."),
        h("button", { type: "button", class: "quiet", disabled: !!state.busy, onclick: () => leave(id) }, "Stop and take the vault shares")) : null) : null);
}

function drawContracts() {
  if (!deployment) return;
  $("contracts").replaceChildren(
    link(`${EXPLORER}/contract/${deployment.dcaEarn}`, "The AzaleaEarn contract"),
    link(`${EXPLORER}/contract/${deployment.vault}`, "The DeFindex vault"),
    link(`${EXPLORER}/contract/${deployment.router}`, "The Soroswap router"),
    link("https://github.com/Souhail99/azalea-cash-yield", "Source code"));
}

function draw() {
  drawWallet();
  drawPreview();
  drawAction();
  drawPlans();
}

// ---- actions ----

async function refresh() {
  const wallet = state.wallet;
  if (!wallet || !deployment) return;
  try {
    const [balance, plans] = await Promise.all([usdcBalance(wallet.address), plansOf(wallet.address)]);
    if (state.wallet !== wallet) return;
    Object.assign(state, { balance, plans, loadError: false });
  } catch {
    if (state.wallet === wallet) state.loadError = true;
  }
  draw();
  // Dates and links are a bonus: the plans stay readable without them. A plan that ended is read only once.
  const complete = ({ id, plan }) => {
    const known = state.history.get(String(id));
    return !plan.active && known && (known.ended || known.orders.length === plan.orders_total);
  };
  await Promise.all((state.plans ?? []).filter((p) => !complete(p)).map(async ({ id }) => {
    const history = await historyOf(id).catch(() => null);
    if (history) state.history.set(String(id), history);
  }));
  if (state.wallet === wallet) drawPlans();
}

/** Runs one action at a time and always says how it ended. */
async function run(first, action) {
  if (state.busy) return;
  const say = (text) => { state.busy = `${text}…`; draw(); };
  state.notice = null;
  say(first);
  try {
    state.notice = (await action(say)) ?? null;
  } catch (error) {
    state.notice = error instanceof Unconfirmed
      ? { bad: true, text: "We don't know yet if this went through. Wait a minute and check your plans before you try again.", hash: error.hash }
      : { bad: true, text: explain(error) };
  }
  state.busy = null;
  await refresh();
  draw();
}

const signing = (text) => (state.wallet.kind === "varial" ? "Approve in Varial, then wait" : text);

const connectTest = () => run("Creating a test wallet", async (say) => {
  state.wallet = testWallet({ create: true });
  await getTestMoney(state.wallet, say);
  return { text: "Your test wallet is ready, with free test USDC." };
});
const connectVarial = () => run("Waiting for Varial", async () => { state.wallet = await varialWallet(); });
const fund = () => run("Getting test money", async (say) => {
  await getTestMoney(state.wallet, say);
  return { text: "Test USDC received." };
});
const start = () => {
  const form = readForm();
  if (!form.problem) return run(signing("Starting your plan"), async () => {
    const { hash } = await startPlan(state.wallet, form);
    return { text: `Your plan is running. The first order goes out within a minute${form.lend && form.orders > 1 ? ", and the rest is already lent" : ""}.`, hash };
  });
};
const stop = (id) => run(signing("Stopping the plan"), async () => {
  const { hash, value } = await stopPlan(state.wallet, id);
  return { text: `Plan stopped. ${format(value, 2)} USDC came back to your wallet.`, hash };
});
const leave = (id) => run(signing("Stopping the plan"), async () => {
  const { hash } = await leaveInShares(state.wallet, id);
  return { text: "Plan stopped. The vault shares are in your wallet.", hash };
});
/** Asks a question in the page's own style. Resolves to true only if the user picks `yes`. Escape means no. */
function ask({ title, text, yes, no }) {
  return new Promise((resolve) => {
    const box = h("dialog", { class: "ask", "aria-labelledby": "ask-title", "aria-describedby": "ask-text" },
      h("form", { method: "dialog" },
        h("h2", { id: "ask-title" }, title),
        h("p", { id: "ask-text" }, text),
        h("div", { class: "choices" },
          h("button", { class: "quiet", value: "no" }, no),
          h("button", { class: "primary", value: "yes" }, yes))));
    box.addEventListener("click", (event) => { if (event.target === box) box.close("no"); }); // a click outside
    box.addEventListener("close", () => { box.remove(); resolve(box.returnValue === "yes"); });
    document.body.append(box);
    box.showModal();
  });
}

async function disconnect() {
  const wallet = state.wallet;
  if (wallet.kind === "test") {
    const running = state.plans?.filter(({ plan }) => plan.active).length;
    const text = running === 0
      ? "None of its plans is running, so you lose nothing but test money. You can create a new one right after."
      : "Its plans keep running, but this browser won't be able to stop them. To get the test budget back, stop them first.";
    if (!(await ask({ title: "Forget this test wallet?", text, yes: "Forget it", no: "Keep it" })) || state.wallet !== wallet) return;
    forgetTestWallet();
  }
  Object.assign(state, { wallet: null, balance: null, plans: null, history: new Map(), notice: null, loadError: false });
  draw();
}

// ---- start ----

$("form").addEventListener("input", () => { drawPreview(); drawAction(); });
$("form").addEventListener("submit", (event) => event.preventDefault());

if (deployment && !window.StellarSdk) {
  state.notice = { bad: true, text: "The Stellar library didn't load. Check your connection and reload the page." };
} else if (deployment) {
  state.wallet = testWallet({ create: false });
}
drawContracts();
draw();
refresh();
setInterval(() => { if (!state.busy && document.visibilityState === "visible") refresh(); }, REFRESH_MS);
setInterval(() => {
  for (const cell of document.querySelectorAll("[data-next]")) cell.textContent = countdown(Number(cell.dataset.next) - now());
}, 1000);
