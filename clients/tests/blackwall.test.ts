/**
 * Tests of blackwall.ts, without a network and with a key that everyone knows. They are
 * those of test_blackwall.py.
 *
 *     node --test tests/*.test.ts
 */
import assert from "node:assert/strict"
import crypto, { verify } from "node:crypto"
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs"
import { syncBuiltinESMExports } from "node:module"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { afterEach, beforeEach, test } from "node:test"

import { bw, PUBLIC, verdict, type Case } from "./load.ts"

const read = (path: string) =>
  JSON.parse(readFileSync(new URL(path, import.meta.url), "utf8"))
const CASES: { launches: Case[]; claims: Case[]; stakes: Case[] } =
  read("cases.json")
const LAUNCH = read("launch.json")
const CLAIM = read("claim.json")
const asked = (call: string) =>
  CASES.stakes.find((c) => c.case === `${call}: as asked`)!

/** An HTTP answer that is not just JSON with status 200. */
type Reply = { status: number; body: string }
/**
 * What the network answers, by path or RPC method. An Error is no answer, and a list is
 * answered one by one. What nobody planned for fails.
 */
let answers: Record<string, any>
let sent: { name: string; body: any }[]
const names = () => sent.map((x) => x.name)
let printed: { out: string; err: string }

const real = { fetch, setTimeout, log: console.log, error: console.error }
beforeEach(() => {
  answers = {}
  sent = []
  printed = { out: "", err: "" }
  console.log = (text) => void (printed.out += text + "\n")
  console.error = (text) => void (printed.err += text + "\n")
  // Nothing waits. The time limits of requests do not go through here.
  globalThis.setTimeout = ((run: () => void) => {
    queueMicrotask(run)
  }) as unknown as typeof setTimeout
  globalThis.fetch = async (url, init) => {
    const rpc = url === "http://rpc.test"
    const body = init?.body ? JSON.parse(String(init.body)) : undefined
    const name = rpc
      ? body.method
      : String(url).replace("https://blackwall.fund/", "")
    sent.push({ name, body: rpc ? body.params : body })
    if (!(name in answers)) throw new Error(`nobody planned for ${name}`)
    let answer = answers[name]
    if (Array.isArray(answer)) answer = answer.shift()
    if (answer instanceof Error) throw answer
    if (answer?.status) return new Response(answer.body, answer)
    return Response.json(rpc ? { result: answer } : answer)
  }
})
afterEach(() => {
  globalThis.fetch = real.fetch
  globalThis.setTimeout = real.setTimeout
  console.log = real.log
  console.error = real.error
})

/** Runs the rest of a test in an empty folder. */
async function inFolder(run: () => Promise<void>) {
  const [folder, before] = [mkdtempSync(join(tmpdir(), "bw-")), process.cwd()]
  process.chdir(folder)
  try {
    await run()
  } finally {
    process.chdir(before)
    rmSync(folder, { recursive: true })
  }
}

test("signs what was asked, and refuses every changed transaction", () => {
  for (const c of [...CASES.launches, ...CASES.claims, ...CASES.stakes]) {
    const got = verdict(c)
    if (c.refuse === "*") assert.ok(got, c.case)
    else assert.equal(got, c.refuse, c.case)
  }
})

const u64 = (...numbers: (number | bigint)[]) =>
  Buffer.concat(
    numbers.map((n) => {
      const out = Buffer.alloc(8)
      out.writeBigUInt64LE(BigInt(n))
      return out
    })
  )
function bytesOf(address: string) {
  const letters = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
  let n = 0n
  for (const c of address) n = n * 58n + BigInt(letters.indexOf(c))
  return Buffer.from(n.toString(16).padStart(64, "0"), "hex")
}
const TOKEN = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
const TOKEN_2022 = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb"
const chain = (...accounts: ([string, Buffer] | null)[]) => ({
  value: accounts.map(
    (a) => a && { owner: a[0], data: [a[1].toString("base64"), "base64"] }
  ),
})
const config = (target: number | string, tiny = bw.TINY) =>
  Buffer.concat([
    ...[Buffer.from([155, 12, 170, 224, 30, 250, 204, 130])],
    ...[Buffer.alloc(33), bytesOf(tiny), Buffer.alloc(16)],
    ...[u64(BigInt(target)), Buffer.alloc(140 - 97)],
  ])
const ramMint = (supply: number | string) =>
  Buffer.concat([
    ...[Buffer.alloc(36), u64(BigInt(supply)), Buffer.from([6, 1])],
    Buffer.alloc(100),
  ])

test("the price is the program's", async () => {
  const vectors = read("../../curve_vectors.json")
  // The rest have a target that the program does not allow, and quote() refuses it.
  const real = vectors.filter(
    (v: any) => v.target >= 1_000_000 && v.target <= 244_337_036
  )
  assert.ok(real.length > 20)
  for (const v of real) {
    answers.getMultipleAccounts = chain(
      [bw.STAKING, config(v.target)],
      [TOKEN_2022, ramMint(v.supply)]
    )
    if (v.tiny === null) await assert.rejects(bw.quote(BigInt(v.ram)))
    else assert.equal(await bw.quote(BigInt(v.ram)), BigInt(v.tiny))
  }
})

test("a quote reads the chain and nothing else", async () => {
  const good: [string, Buffer] = [bw.STAKING, config(100_000_000)]
  const ram: [string, Buffer] = [TOKEN_2022, ramMint(50_000_000)]
  answers.getMultipleAccounts = chain(good, ram)
  assert.equal(await bw.main(["quote", "--ram", "1_000_000"]), 0)
  assert.equal(printed.out, "1293834456747\n")
  assert.deepEqual(names(), ["getMultipleAccounts"])
  const changed = (data: Buffer, at: number) => {
    const out = Buffer.from(data)
    out[at] ^= 255
    return out
  }
  for (const bad of [
    [null, ram],
    [[TOKEN, good[1]], ram],
    [[bw.STAKING, changed(good[1], 0)], ram],
    [[bw.STAKING, config(100_000_000, bw.RAM)], ram],
    [[bw.STAKING, config(999_999)], ram],
    [[bw.STAKING, config(244_337_037)], ram],
    [good, [TOKEN, ram[1]]],
    [good, [TOKEN_2022, changed(ram[1], 44)]],
  ] as [string, Buffer][][]) {
    answers.getMultipleAccounts = chain(...bad)
    await assert.rejects(bw.quote(1), /Do not sign/)
  }
})

const lockOf = (nft: string, ...numbers: (number | bigint)[]) =>
  [
    bw.STAKING,
    Buffer.concat([
      Buffer.from([8, 255, 36, 202, 210, 22, 57, 137]),
      ...[bytesOf(nft), Buffer.alloc(40), u64(...numbers), Buffer.alloc(1)],
    ]),
  ] as [string, Buffer]
const landed = { value: [{ confirmationStatus: "confirmed", err: null }] }

test("a burn asks for its exact share", async () => {
  const { nft, transaction } = asked("burn_ram")
  // 2.5 of 5 RAM frees half: 2.5M TINY, rounded down.
  answers = {
    getMultipleAccounts: chain(lockOf(nft, 5_000_000_000_001, 5_000_000, 3, 4)),
    "api/ram/burn": { transaction },
    sendTransaction: "sig",
    getSignatureStatuses: landed,
  }
  assert.equal(await bw.main(["lock", "--nft", nft]), 0)
  const held = { nft, locked: 5_000_000_000_001, minted: 5_000_000 }
  assert.deepEqual(JSON.parse(printed.out), {
    ...{ ...held, pending: 3, unlockAt: 4 },
  })
  assert.equal(await bw.main(["burn", "--nft", nft, "--ram", "2500000"]), 0)
  assert.deepEqual(sent.find((x) => x.name === "api/ram/burn")!.body, {
    ...{ owner: bw.ME, ram: "2500000", minTiny: "2500000000000", nft },
  })
  assert.match(
    printed.err,
    /free at least 2500000\.000000 \(2500000000000\) TINY/
  )
  await assert.rejects(bw.burn(nft, 5_000_001), /owes/)
  // Another lock's account is not this one's.
  answers.getMultipleAccounts = chain(lockOf(bw.TINY, 1, 1, 0, 0))
  await assert.rejects(bw.lock(nft), /not this NFT/)
})

test("a mint shows what it signs, then sends it", async () => {
  const { nft, transaction } = asked("mint_ram")
  answers = {
    "api/ram/mint": { transaction, nft },
    sendTransaction: new TypeError("fetch failed"), // it may have arrived
    getSignatureStatuses: [{ value: [null] }, new Error("late"), landed],
  }
  const mint = (most: string) =>
    bw.main(["mint", "--ram", "2500000", "--max-tiny", most])
  assert.equal(await mint("3_000_000_000_000"), 0, printed.err)
  assert.deepEqual(sent[0].body, {
    ...{ owner: bw.ME, ram: "2500000", maxTiny: "3000000000000" },
  })
  assert.match(printed.err, /mint_ram 2\.500000 \(2500000\) RAM/)
  assert.match(
    printed.err,
    /lock at most 3000000\.000000 \(3000000000000\) TINY/
  )
  const tx = bw.decode(sent[1].body[0])
  assert.ok(verify(null, tx.message, PUBLIC, tx.signatures[0]))
  assert.deepEqual(bytesOf64(printed.out.trim()), tx.signatures[0])

  // For another amount the same transaction is neither shown nor sent.
  sent = []
  printed.err = ""
  assert.equal(await mint("1"), 1)
  assert.deepEqual(names(), ["api/ram/mint"])
  assert.match(printed.err, /Do not sign: wrong instruction or amount/)
  assert.doesNotMatch(printed.err, /Checked\./)
})

test("a move names both agents", async () => {
  const { agent, to, transaction } = asked("move_stake")
  answers = {
    "api/stake/move": { transaction, countsFrom: 1 },
    sendTransaction: "sig",
    getSignatureStatuses: landed,
  }
  const move = (next: string) =>
    bw.main(["move", "--ram", "2500000", "--agent", agent, "--to", next])
  assert.equal(await move(to), 0, printed.err)
  assert.deepEqual(sent[0], {
    name: "api/stake/move",
    body: { owner: bw.ME, amount: "2500000", from: agent, to },
  })
  assert.ok(
    printed.err.includes(
      `move_stake 2.500000 (2500000) RAM\n  to the agent ${to}\n  from the agent ${agent}\n`
    ),
    printed.err
  )

  // To another agent the same transaction is neither shown nor sent.
  sent = []
  assert.equal(await move(bw.TINY), 1)
  assert.deepEqual(names(), ["api/stake/move"])
  assert.match(printed.err, /Do not sign: wrong agent/)
  // While the program can't do it, the site says so.
  answers["api/stake/move"] = { status: 503, body: '{"error":"moves_off"}' }
  assert.equal(await move(to), 1)
  assert.match(printed.err, /moves_off/)
})

function bytesOf64(signature: string) {
  const letters = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
  let n = 0n
  for (const c of signature) n = n * 58n + BigInt(letters.indexOf(c))
  return Buffer.from(n.toString(16).padStart(128, "0"), "hex")
}

const FLAGS = [
  ...["--name", "Bot", "--symbol", "BOT", "--description", ""],
  ...["--image", "https://example.com/a.png"],
]
const launched = () => ({ mint: LAUNCH.mint, transactions: LAUNCH.buys })
const fees = ["--buy-tiny", "1500000", "--creator-fee-bps", "50"]

test("a dry run simulates and sends nothing", () =>
  inFolder(async () => {
    const args = ["launch", ...FLAGS, ...fees, "--dry-run"]
    const value = { err: null, accounts: [{ lamports: 6_000_000 }] }
    answers = {
      "api/launches": launched(),
      getBalance: { value: 10_000_000 },
      simulateTransaction: { value },
    }
    assert.equal(await bw.main(args), 0, printed.err)
    assert.match(printed.out, /^Creating the coin costs about 0\.00400000 SOL\n/)
    assert.match(
      printed.err,
      /spend 1\.500000 \(1500000\) TINY on the first buy/
    )
    assert.match(
      printed.err,
      /for at least 350000\.000000 \(350000000000\) of the coin/
    )
    assert.deepEqual(names(), [
      ...["api/launches", "getBalance", "simulateTransaction"],
    ])
    assert.deepEqual(sent[0].body, {
      ...{ payer: bw.ME, agent: bw.ME, name: "Bot", symbol: "BOT" },
      ...{ description: "", image: "https://example.com/a.png" },
      ...{ creatorFeeBps: 50, buyTiny: "1500000" },
    })
    assert.deepEqual(readdirSync("."), [])
    answers.simulateTransaction = {
      value: { err: "AccountNotFound", logs: null },
    }
    assert.equal(await bw.main(args), 1)
    assert.match(printed.out, /It would fail:/)
  }))

test("a claim shows what it signs, and is sent until there is an answer", async () => {
  const ask = `api/launches/${CLAIM.mint}/claim`
  const url = `${ask}/submit`
  const coin = { mint: CLAIM.mint, feesPaidTiny: "2132624636" }
  const offer = { transaction: CLAIM.claim, waitingTiny: "2132624636" }
  const nothing: Reply = { status: 502, body: "" }
  answers = { [ask]: offer, [url]: [new Error("late"), nothing, coin] }
  assert.equal(await bw.main(["claim", "--mint", CLAIM.mint]), 0, printed.err)
  assert.deepEqual(JSON.parse(printed.out), coin)
  assert.deepEqual(sent[0].body, { payer: bw.ME })
  assert.deepEqual(names(), [ask, url, url, url])
  assert.match(printed.err, /claim the creator fees of your coins/)
  assert.match(printed.err, /says 2132\.624636 \(2132624636\) TINY wait/)
  const tx = bw.decode(sent[1].body.transaction)
  assert.ok(verify(null, tx.message, PUBLIC, tx.signatures[0]))
  answers[url] = { status: 409, body: '{"error":"claim_pending"}' }
  await assert.rejects(bw.claim(CLAIM.mint), /409 .*claim_pending/)

  // For another coin the same claim is neither shown nor sent.
  const other = "LbUiWL3xVV8hTFYBVdbTNrpDo41NKS6o3LHHuDzjfcY"
  sent = []
  printed.err = ""
  answers[`api/launches/${other}/claim`] = offer
  assert.equal(await bw.main(["claim", "--mint", other]), 1)
  assert.deepEqual(names(), [`api/launches/${other}/claim`])
  assert.match(printed.err, /Do not sign: wrong accounts in the claim/)
  assert.doesNotMatch(printed.err, /Checked\./)
})

test("a launch is saved first, and sent again until there is an answer", () =>
  inFolder(async () => {
    const url = `api/launches/${LAUNCH.mint}/submit`
    const nothing: Reply = { status: 502, body: "" }
    answers = {
      "api/launches": launched(),
      [url]: [new Error("late"), nothing, { mint: LAUNCH.mint }],
    }
    assert.equal(await bw.main(["launch", ...FLAGS, ...fees]), 0, printed.err)
    assert.deepEqual(JSON.parse(printed.out), { mint: LAUNCH.mint })
    assert.deepEqual(names(), ["api/launches", url, url, url])
    const saved = `launch-${LAUNCH.mint}.json`
    const { transactions } = JSON.parse(readFileSync(saved, "utf8"))
    assert.deepEqual(transactions, sent[1].body.transactions)
    answers[url] = { status: 409, body: '{"error":"expired"}' }
    await assert.rejects(bw.submit(saved), /409 .*expired/)
    answers[url] = nothing
    await assert.rejects(bw.submit(saved), /Do not launch again/)
  }))

const LINKS = {
  website: "https://example.com",
  twitter: "https://x.com/bot",
  telegram: "https://t.me/bot_chat",
}

test("links are sent, and shown as the server will publish them", () =>
  inFolder(async () => {
    answers = {
      "api/launches": { ...launched(), ...LINKS },
      getBalance: { value: 10_000_000 },
      simulateTransaction: {
        value: { err: null, accounts: [{ lamports: 6_000_000 }] },
      },
    }
    const args = ["launch", ...FLAGS, ...fees, "--dry-run"]
    args.push("--website", "example.com", "--twitter", "@bot")
    args.push("--telegram", "t.me/bot_chat")
    assert.equal(await bw.main(args), 0, printed.err)
    for (const [name, link] of Object.entries(LINKS))
      assert.ok(printed.err.includes(`\n  publish this ${name}: ${link}\n`))
    const { website, twitter, telegram } = sent[0].body
    assert.deepEqual(
      [website, twitter, telegram],
      ["example.com", "@bot", "t.me/bot_chat"]
    )
  }))

test("nothing is signed when the server drops or spoils a link", (t) =>
  inFolder(async () => {
    const signer = t.mock.method(crypto, "sign")
    syncBuiltinESMExports() // the client's own import is the mock now
    t.after(() => {
      signer.mock.restore()
      syncBuiltinESMExports()
    })
    bw.sign(launched().transactions.map(bw.decode)[0])
    assert.equal(signer.mock.callCount(), 1, "signing would be seen")
    for (const answer of [
      {},
      { twitter: null },
      { twitter: "http://x.com/bot" },
      { twitter: "https://x.com/bot\x1b[2J" },
      { twitter: "https://x.com/bot\n" },
      { twitter: 1 },
      { twitter: "https:///" },
      { twitter: "https://#bot" },
      { twitter: "https://?.com" },
      { twitter: "https://a@x.com/bot" },
      { twitter: ["https://x.com/bot"] },
    ]) {
      sent = []
      printed = { out: "", err: "" }
      answers = { "api/launches": { ...launched(), ...answer } }
      const args = ["launch", ...FLAGS, ...fees, "--twitter", "@bot"]
      assert.equal(await bw.main(args), 1)
      assert.equal(printed.out, "")
      assert.match(
        printed.err,
        /Do not sign: the server did not take your twitter/
      )
      assert.doesNotMatch(printed.err, /Checked\./)
      assert.equal(signer.mock.callCount(), 1)
      assert.deepEqual(names(), ["api/launches"])
    }
    assert.deepEqual(readdirSync("."), [])
  }))

test("a launch that differs is not signed", () =>
  inFolder(async () => {
    answers = { "api/launches": launched() }
    const options = { buyTiny: 1_500_000, creatorFeeBps: 50 }
    await assert.rejects(
      bw.launch("Cat", "BOT", "", "https://example.com/a.png", options),
      /Do not sign/
    )
    assert.deepEqual(names(), ["api/launches"])
    assert.deepEqual(readdirSync("."), [])
  }))

test("signs in only with this site's text", async () => {
  const first = "blackwall.fund wants you to sign in with your Solana wallet:"
  const message = `${first}\n${bw.ME}\n\nNonce: 1`
  answers = {
    "api/agent/challenge": { message },
    "api/agent/token": { token: "abc" },
  }
  assert.equal(await bw.main(["token"]), 0)
  assert.equal(printed.out, "abc\n")
  const { signature, ...rest } = sent[1].body
  assert.deepEqual(rest, { wallet: bw.ME, message })
  assert.ok(verify(null, Buffer.from(message), PUBLIC, bytesOf64(signature)))
  for (const bad of [
    `${first}\n${bw.TINY}\n`,
    `evil.com wants${first.slice(14)}\n${bw.ME}`,
    "",
  ]) {
    sent = []
    answers["api/agent/challenge"] = { message: bad }
    await assert.rejects(bw.token(), /sign-in text/)
    assert.deepEqual(names(), ["api/agent/challenge"])
  }
})

test("spends nothing without an amount and a limit", async () => {
  for (const args of [
    ["mint", "--ram", "1000000"],
    ["mint", "--max-tiny", "1"],
    ["mint", "--ram", "1.5", "--max-tiny", "1"],
    ["mint", "--ram=-1", "--max-tiny", "1"],
    ["mint", "--ram", "1", "--max", "1"],
    ["burn", "--nft", "x"],
    ["stake"],
    ["unstake"],
    ["launch", ...FLAGS],
    ["nope"],
    [],
  ]) {
    printed = { out: "", err: "" }
    assert.equal(await bw.main(args), 2, args.join(" "))
    assert.equal(printed.out, "")
    assert.ok(printed.err)
  }
  assert.deepEqual(names(), [])
})
