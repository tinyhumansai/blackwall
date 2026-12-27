/** Reads one case a line, and answers with one verdict a line. For test_same.py. */
import { createInterface } from "node:readline"

import { verdict } from "./load.ts"

for await (const line of createInterface({ input: process.stdin }))
  console.log(JSON.stringify(verdict(JSON.parse(line))))
