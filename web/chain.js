// Everything that talks to Stellar. Testnet only.
// The SDK comes from the script tag in index.html (window.StellarSdk).
import deployment from "./deployment.js";

export { deployment };
export const EXPLORER = "https://stellar.expert/explorer/testnet";
const RPC = "https://soroban-testnet.stellar.org";
const FRIENDBOT = "https://friendbot.stellar.org";
// The faucet behind testnet.blend.capital: trustlines and 1,000 test USDC, once per account.
const FAUCET = "https://ewqw4hx7oa.execute-api.us-east-1.amazonaws.com";
const VARIAL_SDK = "https://unpkg.com/@stellar/varial-sdk@7.0.0/build/index.min.js";
const TIMEOUT_SECONDS = 120;

const sdk = () => window.StellarSdk;
const passphrase = () => sdk().Networks.TESTNET;
let rpc;
const server = () => (rpc ??= new (sdk().rpc.Server)(RPC));
const pause = (ms) => new Promise((done) => setTimeout(done, ms));
const toHex = (bytes) => Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");

const address = (a) => new (sdk().Address)(a).toScVal();
const number = (n, type) => sdk().nativeToScVal(n, { type });

/** The transaction was sent and its result is unknown. Doing it again could pay twice. */
export class Unconfirmed extends Error {
  constructor(hash) {
    super("The transaction was sent, but its result is still unknown.");
    this.name = "Unconfirmed";
    this.hash = hash;
  }
}

// ---- wallets ----

const STORE = "azalea-cash-yield-test-wallet";
const storage = {
  get: () => { try { return localStorage.getItem(STORE); } catch { return null; } },
  set: (v) => { try { v ? localStorage.setItem(STORE, v) : localStorage.removeItem(STORE); } catch { /* private window */ } },
};

/** A throwaway testnet key kept in this browser, so that nobody needs an extension to try. */
export function testWallet({ create }) {
  const saved = storage.get();
  if (!saved && !create) return null;
  const key = saved ? sdk().Keypair.fromSecret(saved) : sdk().Keypair.random();
  if (!saved) storage.set(key.secret());
  return { kind: "test", address: key.publicKey(), sign: async (tx) => { tx.sign(key); return tx; } };
}
export const forgetTestWallet = () => storage.set(null);

export async function varialWallet() {
  if (!window.freighterApi) {
    await new Promise((done, failed) => {
      const script = Object.assign(document.createElement("script"), { src: VARIAL_SDK, onload: done });
      script.onerror = () => failed(new Error("The wallet library didn't load. Check your connection."));
      document.head.append(script);
    });
  }
  const api = window.freighterApi;
  const unwrap = (answer) => {
    if (answer?.error) throw new Error(answer.error.message ?? "The wallet refused the request.");
    return answer;
  };
  if (!unwrap(await api.isConnected()).isConnected) {
    throw new Error("Varial isn't installed. Get it at varialwallet.com, or use a test wallet.");
  }
  const { address: owner } = unwrap(await api.requestAccess());
  if (unwrap(await api.getNetwork()).networkPassphrase !== passphrase()) {
    throw new Error("Switch Varial to Test Net, then connect again.");
  }
  return {
    kind: "varial",
    address: owner,
    sign: async (tx) => {
      const { signedTxXdr } = unwrap(await api.signTransaction(tx.toXdr(), { networkPassphrase: passphrase(), address: owner }));
      return sdk().TransactionBuilder.fromXdr(signedTxXdr, passphrase());
    },
  };
}

// ---- reads and transactions ----

const call = (contract, fn, args) => new (sdk().Contract)(contract).call(fn, ...args);

function build(account, operation) {
  return new (sdk().TransactionBuilder)(account, { fee: "100000", networkPassphrase: passphrase() })
    .addOperation(operation)
    .setTimeout(TIMEOUT_SECONDS)
    .build();
}

/** Calls a function without sending anything. */
async function read(contract, fn, ...args) {
  const anyone = new (sdk().Account)(deployment.admin, "0");
  const answer = await server().simulateTransaction(build(anyone, call(contract, fn, args)));
  if (answer.error) throw new Error(answer.error);
  return sdk().scValToNative(answer.result.retval);
}

/** Sends a signed transaction and waits until the network has a final answer. */
async function submit(tx) {
  const hash = toHex(tx.hash());
  for (let tries = 0; ; tries++) {
    // No answer doesn't mean "not sent": look the transaction up below instead of inviting a second try.
    const sent = await server().sendTransaction(tx).catch(() => null);
    if (!sent || sent.status === "PENDING" || sent.status === "DUPLICATE") break;
    if (sent.status !== "TRY_AGAIN_LATER" || tries === 5) throw new Error("The network refused the transaction. Try again.");
    await pause(3000);
  }
  const deadline = Number(tx.timeBounds?.maxTime ?? 0) || Date.now() / 1000 + TIMEOUT_SECONDS;
  while (Date.now() / 1000 < deadline + 30) {
    await pause(1500);
    const answer = await server().getTransaction(hash).catch(() => null); // a lost read is not a failure
    if (answer?.status === "SUCCESS") return { hash, value: answer.returnValue && sdk().scValToNative(answer.returnValue) };
    if (answer?.status === "FAILED") throw new Error("The network ran the transaction and it failed. Nothing was spent except the network fee.");
    if (answer && Number(answer.latestLedgerCloseTime) > deadline) throw new Error("The transaction expired before the network took it. Nothing was spent.");
  }
  throw new Unconfirmed(hash);
}

async function send(wallet, operation, { contractCall = true } = {}) {
  const account = await server().getAccount(wallet.address);
  let tx = build(account, operation);
  if (contractCall) tx = await server().prepareTransaction(tx);
  return submit(await wallet.sign(tx));
}

const ERRORS = {
  2: "This plan has already ended.",
  4: "The contract refused these values.",
  6: "Lending is turned off for this asset right now.",
  7: "The lending vault paid nothing back. Try again in a minute.",
};

/** Turns a simulation error into a sentence. Only AzaleaEarn's own codes are translated. */
export function explain(error) {
  const text = String(error?.message ?? error);
  if (!/HostError|Error\(/.test(text)) return text;
  const own = deployment && text.includes(deployment.dcaEarn) && /Error\(Contract, #(\d+)\)/.exec(text);
  if (own && ERRORS[own[1]]) return ERRORS[own[1]];
  return "Stellar refused this call. The lending pool or the exchange may be short of cash. Nothing was spent.";
}

// ---- test money ----

/** USDC units, or null when the account has no trustline or doesn't exist yet. */
export async function usdcBalance(owner) {
  try {
    return await read(deployment.usdc, "balance", address(owner));
  } catch (error) {
    if (/trustline|account entry|#13\)|MissingValue|#6\)/i.test(String(error))) return null;
    throw error;
  }
}

export async function getTestMoney(wallet, say) {
  try {
    await server().getAccount(wallet.address);
  } catch {
    say("Creating your test account");
    const answer = await fetch(`${FRIENDBOT}/?addr=${encodeURIComponent(wallet.address)}`);
    if (!answer.ok) throw new Error("Stellar's friendbot didn't create the account. Try again in a minute.");
  }
  say("Asking for test USDC");
  try {
    await faucet(wallet);
  } catch (error) {
    if (error instanceof Unconfirmed) throw error;
    say("The faucet is busy, so we buy test USDC with test XLM");
    await buyUsdc(wallet);
  }
}

async function faucet(wallet) {
  const answer = await fetch(`${FAUCET}/getAssets?userId=${encodeURIComponent(wallet.address)}`);
  if (!answer.ok) throw new Error("faucet");
  const tx = sdk().TransactionBuilder.fromXdr((await answer.text()).trim().replace(/^"|"$/g, ""), passphrase());
  // Someone else wrote this transaction. Sign it only if all it does is open trustlines and pay this account.
  const harmless = Number(tx.fee) <= 10_000_000 && tx.operations.every((op) =>
    op.type === "changeTrust" || (op.type === "payment" && op.destination === wallet.address));
  if (!harmless) throw new Error("faucet");
  await submit(await wallet.sign(tx));
}

async function buyUsdc(wallet) {
  const [code, issuer] = deployment.usdcLine.split(":");
  if ((await usdcBalance(wallet.address)) === null) {
    await send(wallet, sdk().Operation.changeTrust({ asset: new (sdk().Asset)(code, issuer) }), { contractCall: false });
  }
  const spend = 1_000n * 10_000_000n;
  const path = sdk().nativeToScVal([address(deployment.xlm), address(deployment.usdc)]);
  const quoted = (await read(deployment.router, "router_get_amounts_out", number(spend, "i128"), path)).at(-1);
  await send(wallet, call(deployment.router, "swap_exact_tokens_for_tokens", [
    number(spend, "i128"), number((quoted * 95n) / 100n, "i128"), path, address(wallet.address),
    number(BigInt(Math.floor(Date.now() / 1000) + 600), "u64"),
  ]));
}

// ---- plans ----

export const startPlan = (wallet, { amount, orders, seconds, lend }) =>
  send(wallet, call(deployment.dcaEarn, "create_strategy", [
    address(wallet.address), address(deployment.usdc), address(deployment.xlm), number(amount, "i128"),
    number(orders, "u32"), number(BigInt(seconds), "u64"), lend ? address(deployment.vault) : sdk().nativeToScVal(null),
  ]));

export const stopPlan = (wallet, id) => send(wallet, call(deployment.dcaEarn, "withdraw_remaining", [number(id, "u64")]));
export const leaveInShares = (wallet, id) => send(wallet, call(deployment.dcaEarn, "withdraw_in_shares", [number(id, "u64")]));

export async function plansOf(owner) {
  const ids = await read(deployment.dcaEarn, "ids_of", address(owner));
  return Promise.all([...ids].reverse().slice(0, 10).map(async (id) => {
    const plan = await read(deployment.dcaEarn, "get_strategy", number(id, "u64"));
    const value = plan.active ? await read(deployment.dcaEarn, "current_value", number(id, "u64")) : 0n;
    return { id, plan, value };
  }));
}

/**
 * What happened to a plan and when: { started, ended, orders }, from its events. Times are in seconds.
 * RPC servers scan about half a day of ledgers at once, so older events are missing.
 */
export async function historyOf(id) {
  const { sequence } = await server().getLatestLedger();
  const { events } = await server().getEvents({
    startLedger: Math.max(1, sequence - 9_000),
    filters: [{
      type: "contract",
      contractIds: [deployment.dcaEarn],
      topics: ["created", "order", "stopped", "left_in_shares"].map((name) =>
        [number(name, "symbol").toXdr("base64"), number(id, "u64").toXdr("base64")]),
    }],
    limit: 100,
  });
  const history = { started: null, ended: null, orders: [] };
  for (const event of events) {
    const data = sdk().scValToNative(event.value);
    const at = Date.parse(event.ledgerClosedAt) / 1000 || null;
    if ("number" in data) history.orders.push({ ...data, hash: event.txHash, at });
    else if ("owner" in data) history.started = at;
    else history.ended = at;
  }
  return history;
}
