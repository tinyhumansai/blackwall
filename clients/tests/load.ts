/** Loads blackwall.ts with a key that everyone knows, and says what it thinks of a case. */
import { createPrivateKey, createPublicKey } from "node:crypto"
import { mkdtempSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"

const seed = Buffer.alloc(32, 7)
const der = Buffer.from("302e020100300506032b657004220420", "hex")
const secret = createPrivateKey({
  key: Buffer.concat([der, seed]),
  format: "der",
  type: "pkcs8",
})
export const PUBLIC = createPublicKey(secret)
const address = PUBLIC.export({ format: "der", type: "spki" }).subarray(-32)

const folder = mkdtempSync(join(tmpdir(), "blackwall-"))
const file = join(folder, "key.json")
writeFileSync(file, JSON.stringify([...seed, ...address]))
process.env.SOLANA_KEYPAIR = file
process.env.SOLANA_RPC_URL = "http://rpc.test"
export const bw = await import("../ts/blackwall.ts")
rmSync(folder, { recursive: true })

export type Case = {
  case: string
  refuse: string
  transactions?: string[]
  transaction: string
  [asked: string]: any
}

/** "" if the client would sign this case, or why it refuses. */
export function verdict(c: Case): string {
  try {
    if (c.transactions) {
      const txs = c.transactions.map(bw.decode)
      bw.checkLaunch(txs, c.mint, c.name, c.symbol, c.buy, c.fee)
    } else if (c.claim) {
      bw.checkClaim(bw.decode(c.transaction), c.mint)
    } else {
      const { agent, ram, max_tiny: maxTiny, min_tiny: minTiny, nft, to } = c
      const order = { agent, ram, maxTiny, minTiny, nft, to }
      bw.checkStake(bw.decode(c.transaction), c.call, order)
    }
  } catch (problem) {
    const { message } = problem as Error
    return message.startsWith("Do not sign: ") ? message.slice(13) : "*"
  }
  return ""
}
