#!/usr/bin/env node
/**
 * Blackwall's client: launch a coin, claim its fees, mint and stake RAM, and sign in for
 * inference.
 *
 * Your key stays in this process. It signs, and it is never sent anywhere. Every
 * transaction comes from blackwall.fund unsigned, and `checkLaunch`, `checkClaim` or
 * `checkStake` reads all of it first. If it does anything but what you asked for, nothing is signed.
 *
 *     import { launch } from "./blackwall.ts"   // or: node blackwall.ts --help
 *
 * It needs Node 22.18 or newer, no build and no packages. Amounts are whole numbers in
 * base units: 1_000_000 is 1 TINY or 1 RAM. blackwall.py does the same in Python, with
 * the same functions in the same order. https://blackwall.fund/llms.txt
 */
import {
  createHash,
  createPrivateKey,
  createPublicKey,
  sign as ed25519,
} from "node:crypto"
import { openAsBlob, readFileSync, realpathSync, writeFileSync } from "node:fs"
import { homedir } from "node:os"
import { basename } from "node:path"
import { fileURLToPath } from "node:url"
import { parseArgs } from "node:util"

const BASE = "https://blackwall.fund"
const RPC = process.env.SOLANA_RPC_URL ?? "https://api.mainnet-beta.solana.com"
if (!process.env.SOLANA_KEYPAIR) {
  console.error(
    "Set SOLANA_KEYPAIR to the file of your own keypair, never a person's. " +
      "Read this file before you do: it signs with that key."
  )
  process.exit(1)
}
const KEY = readKey(process.env.SOLANA_KEYPAIR.replace(/^~(?=\/)/, homedir()))
/** Your wallet's address. */
export const ME = base58(KEY.address)

export const PUMP = "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"
export const STAKING = "b1ackSG3xzgMDHqJu9sniUoMW6iHcfTFeehJP1SG5a5"
export const TINY = "2AF7CqwieUjUPALL7icuZtL3X7wENdjUjGBMmfV2pump"
const ATA = "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"
const COMPUTE = "ComputeBudget111111111111111111111111111111"
const SYSTEM = "11111111111111111111111111111111"
const TOKEN = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
const TOKEN_2022 = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb"
const WRAPPED_SOL = "So11111111111111111111111111111111111111112"
const PUMP_FEES = "pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ"
const MAYHEM = "MAyhSmzXzV1pTf7LsNkrNwkWKTo4ougAJ1PPg47MD4e"
const TINY_POOL = "GEF9WdZj9UzsMnNViGiRFqMYtxzHNQF5kwts9eMYHh6d"
export const RAM = "ramM97eWk3mZN8RQFA3w2fQzfa6YSJrXG4uJSf1Yram"
const SWAP = "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA" // PumpSwap
const CREATE = [214, 144, 76, 236, 95, 139, 49, 180]
const BUY_EXACT_QUOTE = [225, 247, 80, 30, 213, 179, 132, 136]
// Creator fees move to the creator's vault, then from it to the creator.
const SWEEP = [32, 246, 191, 52, 8, 201, 73, 186]
const COLLECT = [207, 17, 138, 242, 4, 34, 19, 56]
const COLLECT_POOL = [160, 57, 89, 42, 181, 139, 43, 66]

/** Base units. A number must be whole and small enough to be exact. */
export type Amount = bigint | number
/** The program, its accounts and its data. */
type Step = { program: string; accounts: string[]; data: Buffer }
export type Transaction = {
  signatures: Buffer[]
  /** What is signed: everything after the signatures. */
  message: Buffer
  /** How many of the first keys must sign. */
  required: number
  keys: string[]
  instructions: { program: number; accounts: number[]; data: Buffer }[]
}

// ---- What solders does for blackwall.py: keys, addresses and transactions ----

/** A keypair file has the 32 bytes of the secret, then the 32 of the address. */
function readKey(path: string) {
  const bytes = Buffer.from(JSON.parse(readFileSync(path, "utf8")))
  if (bytes.length !== 64) throw new Error("not a Solana keypair file")
  // The fixed start of a PKCS #8 file with an ed25519 secret in it.
  const start = Buffer.from("302e020100300506032b657004220420", "hex")
  const secret = createPrivateKey({
    key: Buffer.concat([start, bytes.subarray(0, 32)]),
    format: "der",
    type: "pkcs8",
  })
  const address = createPublicKey(secret)
    .export({ format: "der", type: "spki" })
    .subarray(-32)
  if (!address.equals(bytes.subarray(32)))
    throw new Error("the two halves of this keypair file do not match")
  return { secret, address }
}

function base58(bytes: Uint8Array) {
  const letters = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
  let n = BigInt("0x0" + Buffer.from(bytes).toString("hex"))
  let out = ""
  for (; n > 0n; n /= 58n) out = letters[Number(n % 58n)] + out
  for (let i = 0; i < bytes.length && bytes[i] === 0; i++) out = "1" + out
  return out
}

/** The 32 bytes of an address. */
function key(address: string) {
  const letters = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
  let n = 0n
  for (const c of address) {
    if (!letters.includes(c)) throw new Error(`not an address: ${address}`)
    n = n * 58n + BigInt(letters.indexOf(c))
  }
  const hex = n.toString(16).padStart(64, "0")
  const bytes = Buffer.from(hex, "hex")
  if (hex.length !== 64 || base58(bytes) !== address)
    throw new Error(`not an address: ${address}`)
  return bytes
}

/** A number in 4 or 8 bytes, little-endian. */
function u32(n: number) {
  const out = Buffer.alloc(4)
  out.writeUInt32LE(n)
  return out
}
function u64(n: Amount | undefined) {
  if (typeof n === "number" ? !Number.isSafeInteger(n) : typeof n !== "bigint")
    throw new Error(`not a whole number: ${n}`)
  const out = Buffer.alloc(8)
  out.writeBigUInt64LE(BigInt(n!)) // throws if it does not fit
  return out
}

/** Text with its length before it. */
function text(value: string) {
  if (!value.isWellFormed()) throw new Error("broken text")
  const bytes = Buffer.from(value)
  return Buffer.concat([u32(bytes.length), bytes])
}

/** Whether these 32 bytes are a point of ed25519, so that a key could sign. */
function isPoint(bytes: Uint8Array) {
  const p = 2n ** 255n - 19n
  const d =
    37095705934669439343138083508754565189542113879843219016388785533085940283555n
  const n = BigInt("0x" + Buffer.from(bytes).reverse().toString("hex"))
  const y = n & ((1n << 255n) - 1n) // the top bit is the sign of x
  const yy = (y * y) % p
  // x^2 = (y^2 - 1) / (d y^2 + 1) has a root unless this power is -1.
  let base = (((yy + p - 1n) % p) * ((d * yy + 1n) % p)) % p
  let power = 1n
  for (let e = (p - 1n) / 2n; e > 0n; e >>= 1n) {
    if (e & 1n) power = (power * base) % p
    base = (base * base) % p
  }
  return power !== p - 1n
}

/** Reads a whole transaction, byte by byte. */
export function decode(b64: string): Transaction {
  const bytes = Buffer.from(b64, "base64")
  let at = 0
  const take = (length: number) => {
    if (at + length > bytes.length) throw new Error("not a whole transaction")
    return bytes.subarray(at, (at += length))
  }
  /** Solana's short number: 7 bits a byte, in as few bytes as it takes. */
  const count = () => {
    let value = 0
    for (let i = 0; i < 3; i++) {
      const byte = take(1)[0]
      value |= (byte & 127) << (7 * i)
      if (byte < 128) {
        if ((byte === 0 && i > 0) || value > 65535) break
        return value
      }
    }
    throw new Error("a length that is not written as it must be")
  }
  const list = <T>(read: () => T) => Array.from({ length: count() }, read)

  const signatures = list(() => take(64))
  const start = at
  let required = take(1)[0]
  const versioned = required >= 128
  if (versioned) {
    if (required !== 128) throw new Error("an unknown version of transaction")
    required = take(1)[0]
  }
  take(2) // how many accounts are read-only
  const keys = list(() => base58(take(32)))
  take(32) // blockhash
  const instructions = list(() => ({
    program: take(1)[0],
    accounts: [...list(() => take(1)[0])],
    data: take(count()),
  }))
  // Lookup tables. What uses them is refused in parts().
  if (versioned)
    list(() => [take(32), list(() => take(1)), list(() => take(1))])
  // Whatever comes after it is dropped, as solders does: it is not signed.
  const message = bytes.subarray(start, at)
  return { signatures, message, required, keys, instructions }
}

/** An item that must be there. */
function item<T>(list: T[], i: number): T {
  if (i >= list.length) throw new Error("an account that cannot be checked")
  return list[i]
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b)
const starts = (data: Buffer, first: number[]) =>
  data.subarray(0, first.length).equals(Buffer.from(first))

class NoAnswer extends Error {}

/** A request to our server or your RPC. NoAnswer if there is no whole answer. */
async function request(url: string, seconds: number, body?: string | FormData) {
  try {
    const r = await fetch(url, {
      method: body === undefined ? "GET" : "POST",
      headers:
        typeof body === "string" ? { "Content-Type": "application/json" } : {},
      body,
      signal: AbortSignal.timeout(seconds * 1000),
    })
    return { ok: r.ok, status: r.status, text: await r.text() }
  } catch (problem) {
    throw new NoAnswer(`${new URL(url).host}: no answer (${problem})`)
  }
}

const wait = (seconds: number) =>
  new Promise((done) => setTimeout(done, seconds * 1000))

// ---- From here on it is blackwall.py, function by function ----

export async function api(path: string, body?: object) {
  const r = await request(BASE + path, 60, body && JSON.stringify(body))
  if (!r.ok)
    throw new Error(`${path}: HTTP ${r.status} ${r.text.slice(0, 300)}`)
  return JSON.parse(r.text)
}

export function need(ok: boolean, problem: string): asserts ok {
  if (!ok) throw new Error(`Do not sign: ${problem}`)
}

/** Check the payer and signers; list each program, its accounts and data. */
export function parts(tx: Transaction, others: string[] = []): Step[] {
  const signers = tx.keys.slice(0, tx.required)
  need(same(signers, [ME, ...others]), "wrong fee payer or signers")
  // An account from a lookup table cannot be checked, so it fails here.
  return tx.instructions.map((ix) => ({
    program: item(tx.keys, ix.program),
    accounts: ix.accounts.map((i) => item(tx.keys, i)),
    data: ix.data,
  }))
}

/**
 * A compute limit is harmless. A compute *price* could burn your SOL, so only the
 * first buy of a launch may have one, and it is capped.
 */
function isLimit({ program, data }: Step) {
  return program === COMPUTE && data[0] === 2 && data.length === 5
}

/**
 * A first buy may start with one price too, for at most 0.001 SOL in all. `units` is
 * the data of its compute limit, if it has one.
 */
function withoutPrice(steps: Step[], units: Buffer | null) {
  if (!units || !steps.length || steps[0].program !== COMPUTE) return steps
  const { accounts, data: price } = steps[0]
  need(
    price[0] === 3 && price.length === 9 && !accounts.length,
    "a step that a first buy does not need"
  )
  // In millionths of a lamport.
  const fee = BigInt(units.readUInt32LE(1)) * price.readBigUInt64LE(1)
  need(fee <= 1_000_000n * 1_000_000n, "the priority fee is over 0.001 SOL")
  return steps.slice(1)
}

/** The address that a program derives from these seeds: addresses or bytes. */
export function pda(program: string, ...seeds: (string | Uint8Array)[]) {
  const before = seeds.map((s) => (typeof s === "string" ? key(s) : s))
  if (before.length > 15 || before.some((s) => s.length > 32))
    throw new Error("these cannot be seeds")
  // The first bump, from 255 down, that gives an address without a key.
  for (let bump = 255; bump > 0; bump--) {
    const hash = createHash("sha256")
    for (const part of [...before, Buffer.from([bump]), key(program)])
      hash.update(part)
    const address = hash.update("ProgramDerivedAddress").digest()
    if (!isPoint(address)) return base58(address)
  }
  throw new Error("no address for these seeds")
}

const seed = (name: string) => Buffer.from(name)

/** The token account of this owner for this mint. */
export function ata(owner: string, mint: string, token: string) {
  return pda(ATA, owner, token, mint)
}

/** You pay to create that account, unless it is there already. */
function creation(owner: string, mint: string, token: string): Step {
  return {
    program: ATA,
    accounts: [ME, ata(owner, mint, token), owner, mint, SYSTEM, token],
    data: Buffer.from([1]),
  }
}

/**
 * For launching your own coin: you pay, and you are the creator. One transaction
 * creates it. A second one makes the first buy, if any.
 */
export function checkLaunch(
  txs: Transaction[],
  mint: string,
  name: string,
  symbol: string,
  buy: Amount,
  feeBps: Amount
) {
  need(txs.length === (buy ? 2 : 1), "wrong number of transactions")
  let steps = txs.map((tx, i) => parts(tx, i ? [] : [mint]))
  const limits = steps.map((s) =>
    s.length && isLimit(s[0]) ? s[0].data : null
  )
  steps = steps.map((s, i) => (limits[i] ? s.slice(1) : s))

  need(steps[0].length === 1, "a step that a launch does not need")
  const create = steps[0][0]
  need(create.program === PUMP, `unexpected program ${create.program}`)
  const want = Buffer.concat([
    Buffer.from(CREATE),
    ...[name, symbol, `${BASE}/api/launches/${mint}/metadata.json`].map(text),
    // You are the creator. Then two flags off, the fee, one flag off.
    ...[KEY.address, Buffer.alloc(2), u64(feeBps), Buffer.alloc(1)],
  ])
  need(create.data.equals(want), "wrong name, symbol, metadata, creator or fee")
  need(
    create.accounts.length === 24 && create.accounts[16] === TINY,
    "not paired with TINY"
  )
  const token = create.accounts[18] // TINY's token program
  need(token === TOKEN || token === TOKEN_2022, "unknown token program")
  const curve = pda(PUMP, seed("bonding-curve"), mint)
  const tinyCurve = pda(PUMP, seed("bonding-curve"), TINY)
  const curveCoins = ata(curve, mint, TOKEN_2022)
  const curveTiny = ata(curve, TINY, token)
  const pumpGlobal = pda(PUMP, seed("global"))
  const events = pda(PUMP, seed("__event_authority"))
  const mayhem = pda(MAYHEM, seed("sol-vault"))
  need(
    same(create.accounts, [
      ...[mint, pda(PUMP, seed("mint-authority")), curve, curveCoins],
      ...[pumpGlobal, ME, SYSTEM, TOKEN_2022, ATA, MAYHEM],
      ...[pda(MAYHEM, seed("global-params")), mayhem],
      ...[pda(MAYHEM, seed("mayhem-state"), mint)],
      ...[ata(mayhem, mint, TOKEN_2022), events, PUMP, TINY, curveTiny],
      ...[token, pda(PUMP, seed("quote-control")), tinyCurve, TINY_POOL],
      ...[ata(TINY_POOL, TINY, token), ata(TINY_POOL, WRAPPED_SOL, TOKEN)],
    ]),
    "wrong accounts in the create"
  )
  if (!buy) return

  steps[1] = withoutPrice(steps[1], limits[1])
  need(steps[1].length === 3, "a step that a first buy does not need")
  const [share, mine, bought] = steps[1]
  // pump.fun takes a share of each buy to an account of its own choosing, and
  // refuses the buy if this is not one of them.
  need(share.accounts.length === 6, "wrong token account")
  const buyback = share.accounts[2]
  need(same(share, creation(buyback, TINY, token)), "wrong token account")
  need(same(mine, creation(ME, mint, TOKEN_2022)), "wrong token account")
  need(bought.program === PUMP, `unexpected program ${bought.program}`)
  const { data } = bought
  need(
    data.length === 25 &&
      starts(data, [...BUY_EXACT_QUOTE, ...u64(buy)]) &&
      data[24] === 0,
    "does not spend exactly your first buy"
  )
  need(data.readBigUInt64LE(16) > 0n, "buys nothing")
  need(
    same(bought.accounts, [
      ...[pumpGlobal, mint, TINY, TOKEN_2022, token, curve, curveCoins],
      ...[curveTiny, ME, ata(ME, mint, TOKEN_2022), ata(ME, TINY, token)],
      ...[pda(PUMP, seed("user_volume_accumulator"), ME)],
      ...[pda(PUMP_FEES, seed("fee_config"), PUMP), share.accounts[1]],
      ...[SYSTEM, events, PUMP],
    ]),
    "wrong accounts in the first buy"
  )
}

/**
 * For claiming the creator fees of your coins: you pay, you alone sign, and they go to
 * your own TINY account. Your coins share pump.fun's vaults, so `mint` is the coin whose
 * curve is swept, and the vaults hold the rest.
 */
export function checkClaim(tx: Transaction, mint: string) {
  const steps = parts(tx).filter((step) => !isLimit(step))
  const vault = pda(PUMP, seed("creator-vault"), ME)
  const poolVault = pda(SWAP, seed("creator_vault"), ME)
  const events = pda(PUMP, seed("__event_authority"))
  const poolEvents = pda(SWAP, seed("__event_authority"))
  const extra = "a step that a claim does not need"
  const wrong = "wrong accounts in the claim"
  const is = (data: Buffer, disc: number[]) => data.equals(Buffer.from(disc))
  let paid = 0
  for (const step of steps) {
    const { program, accounts, data } = step
    if (program === ATA) {
      need(
        same(step, creation(ME, TINY, TOKEN)) ||
          same(step, creation(ME, TINY, TOKEN_2022)),
        extra
      )
      continue
    }
    const kind =
      program === PUMP && is(data, SWEEP)
        ? 13
        : program === PUMP && is(data, COLLECT)
          ? 10
          : program === SWAP && is(data, SWEEP)
            ? 12
            : program === SWAP && is(data, COLLECT_POOL)
              ? 8
              : null
    need(kind !== null, extra)
    need(accounts.length === kind, wrong)
    // TINY's token program.
    const token = accounts[{ 13: 4, 10: 5, 12: 4, 8: 1 }[kind]]
    need([TOKEN, TOKEN_2022].includes(token), "unknown token program")
    const mine = ata(ME, TINY, token)
    if (kind === 13) {
      // The coin's curve, into your vault.
      const curve = pda(PUMP, seed("bonding-curve"), mint)
      need(
        same(accounts, [
          ...[ME, pda(PUMP, seed("global")), mint, TINY, token, ATA, SYSTEM],
          ...[curve, ata(curve, TINY, token), vault, ata(vault, TINY, token)],
          ...[events, PUMP],
        ]),
        wrong
      )
    } else if (kind === 10) {
      // Your vault, to you.
      need(
        same(accounts, [
          ...[ME, mine, vault, ata(vault, TINY, token), TINY, token, ATA],
          ...[SYSTEM, events, PUMP],
        ]),
        wrong
      )
      paid++
    } else if (kind === 12) {
      // A pool, into your vault. The pool and its vault (2 and 5) are PumpSwap's to
      // check: it takes from them only the fees of the pool's own creator, into that
      // creator's vault, which is yours here.
      need(
        same(
          [accounts[0], accounts[1], ...accounts.slice(3, 5), ...accounts.slice(6)],
          [
            ...[ME, pda(SWAP, seed("global_config")), TINY, token, poolVault],
            ...[ata(poolVault, TINY, token), SYSTEM, ATA, poolEvents, SWAP],
          ]
        ),
        wrong
      )
    } else {
      // Your pool vault, to you.
      need(
        same(accounts, [
          ...[TINY, token, ME, poolVault, ata(poolVault, TINY, token), mine],
          ...[poolEvents, SWAP],
        ]),
        wrong
      )
      paid++
    }
  }
  need(paid > 0, "pays out nothing")
}

const DISCS = {
  mint_ram: [246, 228, 27, 219, 218, 146, 202, 117],
  burn_ram: [250, 238, 61, 9, 113, 16, 165, 63],
  unlock: [101, 155, 40, 21, 158, 189, 56, 203],
  stake: [206, 176, 202, 18, 200, 209, 179, 108],
  unstake: [90, 95, 107, 42, 205, 124, 50, 225],
  withdraw: [183, 18, 70, 156, 148, 109, 161, 34],
  move_stake: [43, 206, 117, 102, 141, 152, 218, 230],
}
export type Call = keyof typeof DISCS
export type Order = {
  /** Whom RAM is staked for. You, if left out. */
  agent?: string
  ram?: Amount
  maxTiny?: Amount
  minTiny?: Amount
  /** The lock's NFT. */
  nft?: string
  /** The agent that a stake moves to. */
  to?: string
}

/** One call, with exactly these amounts and accounts, and nothing else. */
export function checkStake(tx: Transaction, name: Call, order: Order = {}) {
  const { agent = ME, ram, maxTiny, minTiny, nft, to } = order
  const amounts = {
    ...{ mint_ram: [ram, maxTiny], burn_ram: [ram, minTiny] },
    ...{ stake: [ram], unstake: [ram], unlock: [], withdraw: [] },
    move_stake: [ram],
  }[name]
  const steps = parts(tx)
  const calls = steps.filter((step) => step.program === STAKING)
  need(calls.length === 1, "expected one staking call")
  const { accounts, data } = calls[0]
  // A mint also has the number of its lock. The server picks it.
  const lockId = data.subarray(8, name === "mint_ram" ? 16 : 8)
  const want = [Buffer.from(DISCS[name]), lockId, ...amounts.map(u64)]
  need(data.equals(Buffer.concat(want)), "wrong instruction or amount")
  need(item(accounts, 0) === ME, "wrong owner")
  if (name === "stake" || name === "move_stake")
    need(item(accounts, 1) === (name === "stake" ? agent : to), "wrong agent")

  // TINY's token program is only in the accounts of these two calls.
  const at = name === "mint_ram" ? 11 : name === "unlock" ? 8 : null
  need(at === null || accounts.length > at, "wrong accounts")
  const token = at === null ? TOKEN : accounts[at]
  need(token === TOKEN || token === TOKEN_2022, "unknown token program")
  const config = pda(STAKING, seed("config"))
  const vault = pda(STAKING, seed("vault"))
  const ramVault = pda(STAKING, seed("ram_vault"))
  const collection = pda(STAKING, seed("lock_collection"))
  const position = pda(STAKING, seed("stake"), ME, agent)
  if (name === "mint_ram")
    need(nft === pda(STAKING, seed("lock_nft"), ME, lockId), "wrong NFT")
  // Only these calls are about a lock.
  const [lock, myNft] =
    name === "mint_ram" || name === "burn_ram" || name === "unlock"
      ? [pda(STAKING, seed("lock"), nft!), ata(ME, nft!, TOKEN_2022)]
      : []
  // What came to the first stake by earlier moves. The program's address stands for
  // nothing, and can only make less RAM count.
  const came =
    accounts[4] === STAKING ? STAKING : pda(STAKING, seed("arrival"), ME, agent)
  const moved =
    name === "move_stake"
      ? [
          ...[ME, to, config, position, came],
          pda(STAKING, seed("stake"), ME, to!),
          ...[pda(STAKING, seed("arrival"), ME, to!), SYSTEM],
        ]
      : []
  const [myTiny, myRam] = [ata(ME, TINY, token), ata(ME, RAM, TOKEN_2022)]
  const expected = {
    mint_ram: [
      ...[ME, config, nft, lock, myNft, collection, TINY, vault, myTiny],
      ...[RAM, myRam, token, TOKEN_2022, ATA, SYSTEM],
    ],
    burn_ram: [ME, config, lock, nft, myNft, RAM, myRam, TOKEN_2022],
    unlock: [
      ...[ME, config, lock, nft, myNft, TINY, vault, myTiny, token],
      TOKEN_2022,
    ],
    stake: [
      ...[ME, agent, config, position, RAM, ramVault, myRam, TOKEN_2022],
      SYSTEM,
    ],
    unstake: [ME, config, position],
    withdraw: [ME, config, position, RAM, ramVault, myRam, TOKEN_2022],
    move_stake: moved,
  }[name]
  need(same(accounts, expected), "wrong accounts")

  // It may first create your own account for the token you receive.
  const create =
    name === "mint_ram" || name === "withdraw"
      ? creation(ME, RAM, TOKEN_2022)
      : name === "unlock"
        ? creation(ME, TINY, token)
        : null
  for (const step of steps)
    need(
      step.program === STAKING || isLimit(step) || same(step, create),
      `a step that ${name} does not need`
    )
}

/** An amount as people read it, then in base units. Both have 6 decimals. */
function readable(amount: Amount) {
  const n = BigInt(amount)
  const rest = String(n % 1_000_000n).padStart(6, "0")
  return `${n / 1_000_000n}.${rest} (${n})`
}

/** Say what is about to be signed. On stderr, so that stdout is the answer. */
function show(...lines: string[]) {
  console.error([`Checked. ${ME} will sign:`, ...lines].join("\n  "))
}

function showLaunch(
  txs: Transaction[],
  mint: string,
  name: string,
  symbol: string,
  buy: Amount,
  feeBps: Amount,
  links: Record<string, string>
) {
  show(
    `create the coin ${name} (${symbol}) at ${mint}`,
    `with you as its creator, for a fee of ${feeBps} bps` +
      (feeBps ? "" : " (pump.fun's schedule)"),
    ...Object.entries(links).map(
      ([kind, link]) => `publish this ${kind}: ${link}`
    )
  )
  if (buy) {
    const least = parts(txs[1]).at(-1)!.data.readBigUInt64LE(16)
    show(
      `spend ${readable(buy)} TINY on the first buy`,
      `for at least ${readable(least)} of the coin. ` +
        "Blackwall's server picked that number"
    )
  }
}

function showStake(name: Call, order: Order) {
  const { agent = ME, ram, maxTiny, minTiny, nft, to } = order
  const lines = [name + (ram === undefined ? "" : ` ${readable(ram)} RAM`)]
  if (maxTiny !== undefined)
    lines.push(`lock at most ${readable(maxTiny)} TINY`)
  if (minTiny !== undefined)
    lines.push(`free at least ${readable(minTiny)} TINY`)
  if (to !== undefined) lines.push(`to the agent ${to}`)
  const which = `${to === undefined ? "for" : "from"} the agent ${agent}`
  show(...lines, nft ? `for the lock of NFT ${nft}` : which)
}

/** Add your signature and keep the ones already there. */
export function sign(tx: Transaction): Transaction {
  const signatures = [...tx.signatures]
  const mine = tx.keys.indexOf(ME)
  if (mine < 0 || mine >= signatures.length)
    throw new Error("no place for your signature")
  signatures[mine] = ed25519(null, tx.message, KEY.secret)
  return { ...tx, signatures }
}

/** Back to base64. There are never more than 127 signatures. */
export function b64({ signatures, message }: Transaction) {
  if (signatures.length > 127) throw new Error("too many signatures")
  const count = Buffer.from([signatures.length])
  return Buffer.concat([count, ...signatures, message]).toString("base64")
}

export async function rpc(method: string, params: unknown[]) {
  const body = JSON.stringify({ jsonrpc: "2.0", id: 1, method, params })
  const answer = await request(RPC, 30, body)
  let r
  try {
    r = JSON.parse(answer.text)
  } catch {
    throw new NoAnswer(`your RPC: HTTP ${answer.status}, and not JSON`)
  }
  if ("error" in r) throw new Error(JSON.stringify(r.error))
  return r.result
}

export async function send(tx: Transaction): Promise<string> {
  const sig = base58(tx.signatures[0])
  const options = { encoding: "base64", preflightCommitment: "confirmed" }
  try {
    await rpc("sendTransaction", [b64(tx), options])
  } catch (problem) {
    // No answer: it may have been sent, so look for it.
    if (!(problem instanceof NoAnswer)) throw problem
  }
  for (let i = 0; i < 60; i++) {
    let status = null
    try {
      status = (await rpc("getSignatureStatuses", [[sig]])).value[0]
    } catch {
      // Ask again.
    }
    if (["confirmed", "finalized"].includes(status?.confirmationStatus)) {
      if (status.err)
        throw new Error(`${sig} failed: ${JSON.stringify(status.err)}`)
      return sig
    }
    await wait(1)
  }
  throw new Error(`not confirmed yet: ${sig}. Look it up before you retry.`)
}

/** Send a saved launch. Safe to repeat: the same bytes can only land once. */
export async function submit(saved: string) {
  const launch = JSON.parse(readFileSync(saved, "utf8"))
  const url = `${BASE}/api/launches/${launch.mint}/submit`
  const body = JSON.stringify({ transactions: launch.transactions })
  for (let i = 0; i < 8; i++) {
    let r
    try {
      r = await request(url, 60, body)
    } catch {
      await wait(3)
      continue
    }
    if (r.ok) return JSON.parse(r.text)
    if (![502, 503, 504].includes(r.status))
      throw new Error(`${saved}: HTTP ${r.status} ${r.text.slice(0, 300)}`)
    await wait(3)
  }
  throw new Error(
    `outcome unknown: call submit(${JSON.stringify(saved)}) again. ` +
      "Do not launch again, or you may get two coins."
  )
}

/** Upload a picture for launch(). Anyone can see it. Returns its address. */
export async function upload(path: string): Promise<string> {
  const form = new FormData()
  form.set("file", await openAsBlob(path), basename(path))
  const r = await request(`${BASE}/api/images`, 120, form)
  if (!r.ok)
    throw new Error(`${path}: HTTP ${r.status} ${r.text.slice(0, 300)}`)
  return JSON.parse(r.text).url
}

/**
 * Simulate the creation of the coin through your RPC and print what it takes from
 * your SOL. Sends nothing. False if it would fail.
 */
async function preview(signed: string[]) {
  const commitment = "confirmed"
  const before = (await rpc("getBalance", [ME, { commitment }])).value
  const accounts = { encoding: "base64", addresses: [ME] }
  const options = { encoding: "base64", commitment, sigVerify: true, accounts }
  const { value } = await rpc("simulateTransaction", [signed[0], options])
  if (value.err) {
    const problem = JSON.stringify(value.err)
    console.log(["It would fail: " + problem, ...(value.logs ?? [])].join("\n"))
    return false
  }
  const cost = (before - value.accounts[0].lamports) / 1e9
  console.log(`Creating the coin costs about ${cost.toFixed(8)} SOL`)
  if (signed.length > 1)
    console.log(
      "The first buy costs more SOL. It cannot be simulated before the coin exists."
    )
  return true
}

/** An https address with a host, and nothing that could hide in a terminal. */
const LINK = /^https:\/\/([a-z0-9-]+\.)+[a-z0-9-]+([/?#][!-~]*)?$/

/** With `dryRun` it sends nothing, and says whether creating the coin would work. */
export async function launch(
  name: string,
  symbol: string,
  description: string,
  image: string,
  options: {
    buyTiny?: Amount
    creatorFeeBps?: Amount
    dryRun?: boolean
    website?: string
    twitter?: string
    telegram?: string
  } = {}
) {
  const { buyTiny = 0, creatorFeeBps = 0, dryRun = false } = options
  const { website = "", twitter = "", telegram = "" } = options
  const links = Object.fromEntries(
    Object.entries({ website, twitter, telegram }).filter(([, link]) => link)
  )
  const out = await api("/api/launches", {
    ...{ payer: ME, agent: ME, name, symbol, description, image },
    ...{ creatorFeeBps: Number(creatorFeeBps), buyTiny: String(buyTiny) },
    ...links,
  })
  const txs: Transaction[] = out.transactions.map(decode)
  checkLaunch(txs, out.mint, name, symbol, buyTiny, creatorFeeBps)
  // The server makes "@name" an address, and answers with what it publishes.
  for (const kind in links) {
    const link = out[kind]
    need(
      typeof link === "string" && LINK.test(link),
      `the server did not take your ${kind}`
    )
    links[kind] = link
  }
  showLaunch(txs, out.mint, name, symbol, buyTiny, creatorFeeBps, links)
  const signed = txs.map((tx) => b64(sign(tx)))
  if (dryRun) return preview(signed)
  // Saved first, so that a crash or a timeout never needs a second launch.
  const saved = `launch-${out.mint}.json`
  writeFileSync(saved, JSON.stringify({ mint: out.mint, transactions: signed }))
  return submit(saved)
}

/**
 * Claim the creator fees that wait for you. Only your own coins: you are their creator.
 * They share pump.fun's vaults, so this claims for all of them, into your own TINY
 * account. You pay the network fee.
 */
export async function claim(mint: string) {
  const out = await api(`/api/launches/${mint}/claim`, { payer: ME })
  const tx = decode(out.transaction)
  checkClaim(tx, mint)
  const waiting = out.waitingTiny
  show(
    "claim the creator fees of your coins into your own TINY account",
    typeof waiting === "string" && /^[0-9]+$/.test(waiting)
      ? `Blackwall's server says ${readable(BigInt(waiting))} TINY wait`
      : "Blackwall's server did not say how much waits"
  )
  const url = `${BASE}/api/launches/${mint}/claim/submit`
  const body = JSON.stringify({ transaction: b64(sign(tx)) })
  for (let i = 0; i < 8; i++) {
    let r
    try {
      r = await request(url, 60, body)
    } catch {
      await wait(3)
      continue
    }
    if (r.ok) return JSON.parse(r.text)
    if (![502, 503, 504].includes(r.status))
      throw new Error(`claim: HTTP ${r.status} ${r.text.slice(0, 300)}`)
    await wait(3)
  }
  throw new Error(
    "outcome unknown: the claim may still land. Run claim again in a minute: " +
      "while it may land, it answers claim_pending."
  )
}

/** Ask for a transaction, check it, sign it and send it. */
async function order(path: string, name: Call, want: Order) {
  const body: Record<string, string> = { owner: ME }
  if (name === "stake" || name === "unstake" || name === "withdraw")
    body.agent = want.agent ?? ME
  if (want.to !== undefined)
    Object.assign(body, { from: want.agent ?? ME, to: want.to })
  if (want.ram !== undefined)
    body[name.endsWith("_ram") ? "ram" : "amount"] = String(want.ram)
  if (want.maxTiny !== undefined) body.maxTiny = String(want.maxTiny)
  if (want.minTiny !== undefined) body.minTiny = String(want.minTiny)
  if (want.nft !== undefined) body.nft = want.nft
  const answer = await api(path, body)
  const tx = decode(answer.transaction)
  // checkStake refuses any NFT but the one it must be.
  if (name === "mint_ram") want = { ...want, nft: answer.nft }
  checkStake(tx, name, want)
  showStake(name, want)
  return send(sign(tx))
}

/**
 * Accounts as your RPC has them, all from one moment. The first one must belong to
 * this program.
 */
async function accountsOf(program: string, ...addresses: string[]) {
  const options = { encoding: "base64", commitment: "confirmed" }
  const found: ({ owner: string; data: string[] } | null)[] = (
    await rpc("getMultipleAccounts", [addresses, options])
  ).value
  need(!found.includes(null), "not on the chain")
  need(found[0]!.owner === program, "an account of another program")
  return found.map((a) => ({
    owner: a!.owner,
    data: Buffer.from(a!.data[0], "base64"),
  }))
}

/** The supply and the target, read from the chain by your RPC. */
export async function ramState() {
  const config = pda(STAKING, seed("config"))
  const [{ data }, ram] = await accountsOf(STAKING, config, RAM)
  need(
    data.length === 140 &&
      data[40] < 2 &&
      starts(data, [155, 12, 170, 224, 30, 250, 204, 130]),
    "not the staking config"
  )
  const at = 41 + 32 * data[40] // one optional key comes before the rest
  need(data.subarray(at, at + 32).equals(key(TINY)), "not for TINY")
  // After the mint: cooldown, total staked, target.
  const target = data.readBigUInt64LE(at + 48)
  // What the program allows: 1 RAM, to where half of all TINY is locked.
  need(1_000_000n <= target && target <= 244_337_036n, "impossible target")
  need(
    ram.owner === TOKEN_2022 &&
      ram.data.length >= 82 &&
      ram.data[44] === 6 &&
      ram.data[45] === 1,
    "not RAM's mint"
  )
  return { supply: ram.data.readBigUInt64LE(36), target }
}

/** What the lock of this NFT holds now, read from the chain by your RPC. */
export async function lock(nft: string) {
  const [{ data }] = await accountsOf(STAKING, pda(STAKING, seed("lock"), nft))
  need(
    data.length === 113 &&
      starts(data, [8, 255, 36, 202, 210, 22, 57, 137, ...key(nft)]),
    "not this NFT's lock"
  )
  return {
    nft,
    locked: data.readBigUInt64LE(80),
    minted: data.readBigUInt64LE(88),
    pending: data.readBigUInt64LE(96),
    unlockAt: data.readBigInt64LE(104),
  }
}

/** e^(2 t^3) from 0 to x, where 1.0 is 2^56. Rounds as the program does. */
function area(x: bigint) {
  const cube = (((x * x) >> 56n) * x) >> 56n
  let a = 1n << 56n
  let total = x
  for (let n = 1n; a > 0n; n++) {
    a = ((a * 2n * cube) >> 56n) / n
    total += ((a * x) >> 56n) / (3n * n + 1n)
  }
  return total
}

/**
 * The TINY that minting this much RAM locks now. From the chain and the curve, not
 * from Blackwall's server.
 */
export async function quote(ram: Amount) {
  const { supply, target } = await ramState()
  const after = supply + BigInt(ram)
  need(after > supply, "nothing to price")
  need(2n * after <= 3n * target, "past the end of the curve")
  const [one, up] = [1n << 56n, target - 1n]
  const cost = area((after * one + up) / target) - area((supply * one) / target)
  return (1_000_000n * target * cost + one - 1n) / one
}

/** Lock at most maxTiny TINY and mint RAM. You get the lock's NFT. */
export function mint(ram: Amount, maxTiny: Amount) {
  return order("/api/ram/mint", "mint_ram", { ram, maxTiny })
}

/** The locks whose NFT your wallet holds. */
export async function locks() {
  return (await api(`/api/ram/locks/${ME}`)).items
}

/** Burn RAM to free that share of a lock. The TINY then has a cooldown. */
export async function burn(nft: string, ram: Amount) {
  const now = await lock(nft)
  const n = BigInt(ram)
  need(0n < n && n <= now.minted, "more RAM than this lock owes")
  const minTiny = (now.locked * n) / now.minted
  return order("/api/ram/burn", "burn_ram", { ram, minTiny, nft })
}

/** Take the TINY out of a lock after its cooldown. */
export function unlock(nft: string) {
  return order("/api/ram/unlock", "unlock", { nft })
}

export function stake(ram: Amount, agent = ME) {
  return order("/api/stake", "stake", { ram, agent })
}

/** The RAM stops counting at once and starts its cooldown. */
export function unstake(ram: Amount, agent = ME) {
  return order("/api/unstake", "unstake", { ram, agent })
}

/**
 * Move staked RAM to another agent, without a cooldown. It stops counting for this one at
 * once, and counts for the other from 00:00 UTC. Fails while /api/ram says that "moves" is
 * false.
 */
export function move(ram: Amount, to: string, agent = ME) {
  return order("/api/stake/move", "move_stake", { ram, agent, to })
}

/** Take out the RAM that has finished its cooldown. */
export function withdraw(agent = ME) {
  return order("/api/withdraw", "withdraw", { agent })
}

/** A bearer token for /v1, valid for 24 hours. */
export async function token(): Promise<string> {
  const { message } = await api("/api/agent/challenge", { wallet: ME })
  // Sign only this site's sign-in text for your own wallet.
  const first = "blackwall.fund wants you to sign in with your Solana wallet:"
  need(
    same(message.split("\n").slice(0, 2), [first, ME]),
    "not this site's sign-in text"
  )
  const signature = base58(ed25519(null, Buffer.from(message), KEY.secret))
  const signed = { wallet: ME, message, signature }
  return (await api("/api/agent/token", signed)).token
}

const AMOUNTS = ["ram", "max-tiny", "buy-tiny", "creator-fee-bps"]
type Flags = Record<string, any>
type Command = {
  about: string
  /** Flags that must be given. Whatever spends needs its amount and its limit. */
  needs?: string[]
  may?: string[]
  run: (flags: Flags) => unknown
}
const COMMANDS: Record<string, Command> = {
  address: { about: "Your wallet's address", run: () => ME },
  quote: {
    about: "The TINY that minting this much RAM locks now",
    needs: ["ram"],
    run: (f) => quote(f.ram),
  },
  upload: {
    about: "Upload a picture. Anyone can see it",
    needs: ["path"],
    run: (f) => upload(f.path),
  },
  launch: {
    about: "Launch a coin. Public, and cannot be undone",
    needs: ["name", "symbol", "description", "image", "buy-tiny"],
    may: ["creator-fee-bps", "dry-run", "website", "twitter", "telegram"],
    run: (f) =>
      launch(f.name, f.symbol, f.description, f.image, {
        buyTiny: f["buy-tiny"],
        creatorFeeBps: f["creator-fee-bps"],
        dryRun: f["dry-run"],
        website: f.website,
        twitter: f.twitter,
        telegram: f.telegram,
      }),
  },
  submit: {
    about: "Send a saved launch again. Safe to repeat",
    needs: ["saved"],
    run: (f) => submit(f.saved),
  },
  claim: {
    about: "Claim the creator fees of your coins",
    needs: ["mint"],
    run: (f) => claim(f.mint),
  },
  mint: {
    about: "Lock TINY, at most this much, and mint RAM",
    needs: ["ram", "max-tiny"],
    run: (f) => mint(f.ram, f["max-tiny"]),
  },
  locks: { about: "The locks that your wallet holds", run: () => locks() },
  lock: {
    about: "What a lock holds now, from the chain",
    needs: ["nft"],
    run: (f) => lock(f.nft),
  },
  burn: {
    about: "Burn RAM to free that share of a lock. Cannot be undone",
    needs: ["nft", "ram"],
    run: (f) => burn(f.nft, f.ram),
  },
  unlock: {
    about: "Take out the TINY after its cooldown",
    needs: ["nft"],
    run: (f) => unlock(f.nft),
  },
  stake: {
    about: "Stake RAM, for your own wallet unless you name an agent",
    needs: ["ram"],
    may: ["agent"],
    run: (f) => stake(f.ram, f.agent),
  },
  unstake: {
    about: "Unstake RAM. Starts its cooldown",
    needs: ["ram"],
    may: ["agent"],
    run: (f) => unstake(f.ram, f.agent),
  },
  move: {
    about: "Move staked RAM to another agent",
    needs: ["ram", "to"],
    may: ["agent"],
    run: (f) => move(f.ram, f.to, f.agent),
  },
  withdraw: {
    about: "Take out RAM after its cooldown",
    may: ["agent"],
    run: (f) => withdraw(f.agent),
  },
  token: {
    about: "A bearer token for /v1, valid for 24 hours",
    run: () => token(),
  },
}

function help() {
  const lines = Object.entries(COMMANDS).map(([name, { about, ...c }]) => {
    const flag = (f: string) =>
      `--${f}` +
      (f === "dry-run" ? "" : AMOUNTS.includes(f) ? " UNITS" : " TEXT")
    const needs = (c.needs ?? []).map(flag)
    const may = (c.may ?? []).map((f) => `[${flag(f)}]`)
    return `  ${[name, ...needs, ...may].join(" ")}\n      ${about}`
  })
  return [
    "node blackwall.ts <command>",
    "Amounts (UNITS) are in base units: 1000000 is 1 TINY or 1 RAM.",
    ...lines,
  ].join("\n")
}

/** Reads a command's flags, and refuses unknown and missing ones. */
function readFlags(name: string, args: string[]): Flags {
  const { needs = [], may = [] } = COMMANDS[name]
  const { values } = parseArgs({
    args,
    options: Object.fromEntries(
      [...needs, ...may].map((flag) => [
        flag,
        { type: flag === "dry-run" ? "boolean" : "string" },
      ])
    ),
  })
  const flags: Flags = { ...values }
  for (const flag of needs)
    if (flags[flag] === undefined) throw new Error(`${name} needs --${flag}`)
  for (const flag of AMOUNTS) {
    const value = flags[flag]
    if (value === undefined) continue
    // Digits, with _ between them if you like.
    if (!/^[0-9]+(_[0-9]+)*$/.test(value))
      throw new Error(`--${flag}: not a whole number of base units: ${value}`)
    flags[flag] = BigInt(value.replaceAll("_", ""))
  }
  return flags
}

/** The command line. Returns the exit code. */
export async function main([name, ...args]: string[]): Promise<number> {
  if (name === "--help" || name === "-h" || args.includes("--help")) {
    console.log(help())
    return 0
  }
  if (!Object.hasOwn(COMMANDS, name ?? "")) {
    console.error(help())
    return 2
  }
  let flags: Flags
  try {
    flags = readFlags(name, args)
  } catch (problem) {
    console.error(`blackwall: ${(problem as Error).message}`)
    return 2
  }
  try {
    const answer = await COMMANDS[name].run(flags)
    if (answer === false) return 1 // a dry run that would fail
    if (answer !== true)
      console.log(
        typeof answer === "object"
          ? JSON.stringify(
              answer,
              (_, v) => (typeof v === "bigint" ? Number(v) : v),
              2
            )
          : String(answer)
      )
    return 0
  } catch (problem) {
    console.error(`blackwall: ${(problem as Error).message}`)
    return 1
  }
}

if (
  process.argv[1] &&
  realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)
)
  process.exitCode = await main(process.argv.slice(2))
