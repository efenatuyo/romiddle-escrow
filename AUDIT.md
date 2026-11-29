# RoMiddle escrow: security review

This is RoMiddle's own review of the escrow, not a report from an outside
security firm. It lists everything we found, what we changed, how we tested it,
and the risks that remain. Read it next to the code in this repository.

Last updated: 2026-11-29.

## What was reviewed

| Part | Where | Holds money? |
|---|---|---|
| `RoMiddleEscrow` v2 and its deposit boxes | `contracts/src/RoMiddleEscrow.sol` | Yes, every escrowed payment |
| The server that signs orders and pays gas (the keeper) | not public; behaviour described below | No |
| RoMiddle's local oracle, the stand-in for Chainlink | `workflow/escrow-watch` has the same checks | No, but it decides outcomes |
| The Solana program | `solana/` | Not live (parked) |

Deployed contracts, the same address on Ethereum, BNB Chain and Avalanche C-Chain:

- **v2** (current): `0x4618783B7B303ACc3F88B1ce52aC54F52ab233Dd`
- v1 (2026-11-28 to 2026-11-29): `0x3F8eCD78eF874Edf838c6eE3Af7362974e5Cc4b1`. It never took an order and is no longer used.

Compiler: solc 0.8.38, optimizer 200 runs, `evm_version = cancun`, no metadata
hash, so anyone can rebuild the exact bytecode from this repository.

## How we reviewed it

1. Read every line of the contract against the order rules in the README,
   looking for any path where money leaves the contract other than to the
   order's own buyer, its own seller, or the fee address.
2. Wrote tests for every rule and every finding: unit tests, a fuzzed invariant
   test (money in equals money out plus money still escrowed), and fork tests
   that run the contract against the real USDT and USDC on all three chains.
3. Ran Slither and went through each result by hand.
4. Checked the server's encoding against the compiled contract on a local
   chain, so the order ids, deposit addresses and calls the server makes are
   the ones the contract computes.

## Who can do what

| Role | Can | Cannot |
|---|---|---|
| Anyone | fund a signed order, release after the warranty, refund an expired or stuck order, return stray or wrong-network coins to the buyer, push a queued payout to its owner | choose where any of that money goes |
| Order signer (server key) | sign the terms of new orders | touch an order once funded |
| Oracle (server key until Chainlink) | report what Roblox shows for open orders | send money anywhere except to that order's buyer or seller |
| Owner (cold wallet) | pause new orders at once; propose a new signer, fee address, oracle or workflow, applied 2 days later | move any escrowed money, change an open order's buyer, seller or price |

## Findings

Severity: **Critical** means money could go to the wrong person; **High**
means money could be lost or stuck; **Medium** and **Low** mean a weaker
guarantee or a smaller loss.

### Critical

**C-1. A seller could be paid without delivering (fixed 2026-11-27, before mainnet).**
"Unknown" covered both "the inventory is private" and "the request failed". A
seller who moved the item to another account, while the buyer lookup failed
twice, got paid as if the buyer had gone private. The contract now has a separate
`ITEM_HIDDEN` code that only counts when Roblox itself says the inventory is
private or the account is gone, and an order with any failed request is skipped
for that round.

**C-2. Orders the oracle never looked at could be refunded after delivery (fixed 2026-11-27, before mainnet).**
The workflow read only the first 30 open orders and had budget for about 5.
An order nobody observed reached `refundStuck` after 14 days, so a buyer who had
the item also got the money back. The oracle now pages through every open order
and spends its request budget order by order.

### High

**H-1. A payment sent on the wrong network was locked forever (fixed in v2, 2026-11-29).**
The contract has the same address on all three chains, so an order's deposit
address on Ethereum is also a valid address on BNB Chain and Avalanche. But an
order id includes the chain id, so no order on the other chain could ever pull
from that address. Coins sent there could not be recovered by anyone, us
included. v2 adds `sweepForeign(sourceChainId, terms, token)`: it works out the
order id those terms have on the source chain, pulls that deposit box on this
chain and sends everything in it to the order's buyer. Anyone may call it, and
our keeper does it on its own. It cannot touch a real order on the same chain,
because a different chain id can never produce that order's id (tested, including
a fuzz test), and made-up terms point at an empty address.

### Medium

**M-1. Solana: an unfunded order's refund could be blocked (fixed 2026-11-27).**
Anyone could send a tiny amount of SOL to the order account and block
`refund_unfunded` forever. The check now looks at the account owner, not its
balance. The Solana escrow is not live.

### Low

**L-1. An owner change could silently cut an address short (fixed in v2).**
`propose` took any 32-byte value, and `applyParam` kept only the low 20 bytes for
an address. A mistyped value would have set a different address than intended.
v2 refuses address values with any of the top 12 bytes set.

**L-2. Terms checks (fixed 2026-11-27).**
The contract now refuses terms with a zero item or filler id, a filler that is
the item itself, or the same Roblox account on both sides, and skips observation
codes it doesn't know.

**L-3. The oracle's transactions could do nothing (fixed 2026-11-27).**
Gas estimation picked a limit at which `onReport` stops early without
reverting, so a report could be mined and change nothing. The oracle now sends
a gas floor.

**L-4. No warning when the oracle stops reporting (fixed 2026-11-29).**
If the oracle is down for 14 days, `refundStuck` refunds an open order even if
the item was delivered. The keeper now raises an alert when an open order has had
no report for 3 hours, so an outage gets fixed long before that.

### Server findings (no escrow money involved)

- Order terms are validated with the same rules as the contract before they are
  signed, so the server never signs an order the contract would refuse.
- A coin other than the order's own, sent to its deposit on the right network,
  is returned through `sweepStray` once the order closes. A coin sent on the
  wrong network is returned through `sweepForeign` within minutes. Both skip
  amounts worth less than the gas.
- Each network's keeper sends one transaction at a time, so two ticks cannot
  reuse a nonce or fund the same order twice.

## Slither

84 results, all reviewed. None is a real issue:

- *Reentrancy* in `fund`, `refundUnfunded`, `sweepStray`, `sweepForeign`: the
  only external call before the state writes is to our own deposit box, and
  every function that moves money is `nonReentrant`. The contract only accepts
  the native coin while it is pulling from a box.
- *Unused return* from `cloneDeterministic` and `pull`: the amount is measured
  from the contract's own balance before and after, which also handles tokens
  that take a fee.
- *Strict equality*, *timestamp*, *assembly*, *low-level call*: intended. The
  assembly is the payout call that copies no return data, so a recipient can't
  make a payout run out of gas with a huge reply.

## Tests

- 110 contract tests (unit, fuzz, invariant), all passing.
- 7 fork tests of v2 against the live chains: same address on all three, a full
  USDT and USDC order on BNB Chain (18 decimals) and Avalanche (6 decimals), and
  real wrong-network recoveries (BNB Chain USDT sent for an Ethereum order,
  AVAX sent for a BNB Chain order).
- 6 fork tests of real USDT and USDC orders on Ethereum.
- The server's order ids, deposit addresses and `sweepForeign` call checked
  against the compiled contract on a local chain.

Measured gas: funding a token order about 400k, delivery report and payout
about 165k, a wrong-network return about 151k.

## Risks that remain

1. **Our own oracle.** Until Chainlink switches us on, one RoMiddle key reports
   what Roblox shows. It can only pay an order's own buyer or seller, but you are
   trusting it to report honestly. The switch is a 2-day timelocked change,
   visible on-chain before it happens.
2. **One server holds the order signer and the oracle key.** Someone who took
   over that server could create a fake seller listing, sign orders for it and
   report them as delivered, so buyers of that listing would lose their payment.
   They could not take money from any other order. Moving to Chainlink removes
   the oracle half of this.
3. **The owner is one cold wallet, not a multisig.** It cannot move escrowed
   money, but it can pause new orders and, with 2 days' notice, change the signer,
   fee address and oracle. A multisig is planned.
4. **Pausing.** If new orders are paused after a buyer paid but before the order
   was funded, the buyer gets the payment back minus the refund fee.
5. **The fee address is read when an order closes.** A fee address change also
   applies to orders already open. It never changes what the buyer or seller gets.
6. **Roblox.** Outcomes rest on Roblox's public inventory data. The "gone from
   both sides" refund relies on Roblox's trade hold; a reversal that sends the
   copy to an earlier owner, not our seller, can't be proven.
7. **Coins and networks.** Coins sent on any network other than Ethereum, BNB
   Chain or Avalanche C-Chain cannot be recovered, and amounts worth less than
   the gas to return them stay in the deposit box.
8. **Token issuers.** Tether and Circle can freeze addresses, and BNB Chain's USDT
   and USDC are Binance-issued tokens backed by Binance. A payout to a frozen
   address waits in the contract's claim queue instead of blocking the order.

## Not reviewed here

The Chainlink CRE workflow's deployment (it isn't deployed yet), the Solana
program on mainnet (not deployed), and RoMiddle's website and accounts.
