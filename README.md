# RoMiddle escrow

This is the escrow behind [RoMiddle](https://romiddle.store), a marketplace for Roblox limiteds.

When you buy from a seller, your payment doesn't go to us or to the seller. It goes into this contract. A Chainlink workflow looks at Roblox's public inventory API and reports what it sees, and the contract pays out based on that. Nobody can pull money out of it or change an outcome, us included. The owner key can pause new orders right away. It can also change the order signer, the fee address and which Chainlink workflow the contract listens to, but each change only takes effect 2 days after it's announced on-chain, and none of them can move money that's already in there.

## Right now: our own oracle, then Chainlink

Until Chainlink switches us on, the reports come from RoMiddle's own oracle
instead of a group of independent Chainlink nodes. It runs the same checks with
the same rules, and the contract applies them exactly as it would Chainlink's.
What that means for you: the oracle can only ever pay an order's own buyer or
seller, never itself, but until the switch you're trusting it to report what
Roblox shows. On Solana the reports go through `solana/programs/local_forwarder`,
which calls the escrow the same way Chainlink's forwarder does, signed by one
key. The switch to Chainlink is a 2-day timelocked change on the contract, so
it's public before it happens.

## How an order goes

1. Before you pay, we check that the seller still has the exact copy, that your inventory is public, and that you own a small limited to put in the trade (Roblox needs an item on both sides).
2. You pay into a deposit address made for your order. The order terms (price, both Roblox accounts, the exact copy, your refund address, the seller's payout address, the warranty) are fixed in that address before you send anything.
3. The seller's account sends the trade. You have 5 minutes to accept.
4. The contract follows what Roblox shows:
   - The copy is in your inventory: delivered.
   - Still with the seller (seen twice, 30 minutes apart): you get refunded.
   - Gone from both: you get refunded and the seller is flagged.
   - It left the seller but your inventory went private (or your account is gone): the seller gets paid after 30 minutes. This only counts when Roblox itself answers that your inventory is private. If Roblox doesn't answer, nothing is written for that order.
5. With no warranty, the seller is paid as soon as delivery is confirmed. With a warranty (1, 3 or 7 days), the seller is paid when it ends.

Refunds lose only the network fee.

## What the warranty covers

Only Roblox reversing the trade. When Roblox reverses a trade, the item goes back to a past owner and the small item you traded comes back to you with no trade hold. A normal trade always puts a 2-day hold on it. So if, during the warranty, the item is gone from your inventory and your small item shows up again without a hold, you get your money back and the seller is flagged.

It doesn't cover a hacked or banned account, or you selling the item. If your inventory is private, nothing can be proven and the seller is paid when the warranty ends.

The exact copy also counts if it shows up in the seller's inventory again before the warranty ends (seen twice, 30 minutes apart): you get your money back and the seller is flagged. That catches a reversal even if the seller handed your small item back first. Sellers see each copy's UAID and the date it's safe in their dashboard, and they're told not to take it back in any trade until then.

## Checks and fees

The workflow runs every 10 minutes. Chainlink allows 15 Roblox requests per run, so each run checks as many orders as fit: orders waiting for delivery first, then orders in their warranty, taking turns so every order is seen regularly. An order whose requests don't all get a clean answer is skipped for that run, never reported half-read. Something new gets written to the contract right away. If nothing changed, nothing is written, except one "still fine" note every 12 hours during a warranty, because a reversal only counts if your small item was seen missing within the last 44 hours.

Writing to the chain costs gas. You pay that as the network fee shown at checkout, so the price you see already covers the whole order.

## What's here

- `contracts/src/RoMiddleEscrow.sol`: the contract.
- `workflow/escrow-watch`: the Chainlink CRE workflow that reads open orders, checks Roblox and reports back. `main.ts` is the EVM version, `main-solana.ts` the Solana one (it reads the program's order index and writes one report per order).
- `solana/programs/romiddle_escrow`: the same escrow as an Anchor program for Solana. `test_forwarder` is test-only: it calls the program the way Chainlink's forwarder does. `local_forwarder` is the relay our own oracle reports through until Chainlink is live.

## Build it yourself

Contract (needs [Foundry](https://getfoundry.sh)):

```
cd contracts
forge install OpenZeppelin/openzeppelin-contracts@v5.4.0 --no-git
forge build
```

The build settings are in `foundry.toml`. They leave out the metadata hash, so you get the same bytecode we deployed. Comments are taken out of all the code here. The contract still compiles to exactly the bytecode we deployed.

Workflow (needs [Bun](https://bun.sh) and the [CRE CLI](https://docs.chain.link/cre)):

```
cd workflow/escrow-watch
bun install
bun x cre-setup
bun test
cd ..
cre workflow simulate escrow-watch --target local-simulation --non-interactive --trigger-index 0
```

The simulation reads the open orders from the testnet contract and checks them against Roblox for real. It doesn't write anything.

Solana program (needs the Solana CLI and Anchor 1.2):

```
cd solana
cargo test           # builds the program and runs the LiteSVM tests
cargo-build-sbf --manifest-path programs/romiddle_escrow/Cargo.toml --sbf-out-dir target/deploy
```

Solana workflow: `cre workflow simulate escrow-watch -T solana-simulation`.

## Where it runs

Mainnet, the same address on all three networks:
[`0x4618783B7B303ACc3F88B1ce52aC54F52ab233Dd`](https://etherscan.io/address/0x4618783B7B303ACc3F88B1ce52aC54F52ab233Dd)
on Ethereum, [BNB Chain](https://bscscan.com/address/0x4618783B7B303ACc3F88B1ce52aC54F52ab233Dd)
and [Avalanche C-Chain](https://snowtrace.io/address/0x4618783B7B303ACc3F88B1ce52aC54F52ab233Dd).
It takes ETH, USDT and USDC on Ethereum, BNB, USDT and USDC on BNB Chain, and AVAX,
USDT and USDC on Avalanche. This is v2: it also sends back a payment made on the
wrong one of these three networks (`sweepForeign`). v1 at
`0x3F8eCD78eF874Edf838c6eE3Af7362974e5Cc4b1` never took an order and is retired.

BNB Chain testnet: [`0xcF7a543EbeEA07345297F223330055380bb8698B`](https://testnet.bscscan.com/address/0xcF7a543EbeEA07345297F223330055380bb8698B) (reports from our oracle)

Solana devnet only: program [`DkV2kEcTwyJE2CPt1XwfsqZRYLyCKm3HMdzfWGo9ktcz`](https://explorer.solana.com/address/DkV2kEcTwyJE2CPt1XwfsqZRYLyCKm3HMdzfWGo9ktcz?cluster=devnet), relay [`E1rw6k9dNPSyC3Nur4b7e8rSjWopyw7qC5jqtithkPTb`](https://explorer.solana.com/address/E1rw6k9dNPSyC3Nur4b7e8rSjWopyw7qC5jqtithkPTb?cluster=devnet). On devnet both can still be upgraded; on mainnet they will be made final, so nobody can change their code.

## Security review

[AUDIT.md](AUDIT.md) is our own review of the contract, the server that signs
orders and the oracle: every finding, what changed, the tests, and the risks
that remain. It is not an outside audit.

## License

All rights reserved. This code is here so you can see how the escrow works and check it against the deployed contract. It can't be used, copied or reused anywhere else. See [LICENSE](LICENSE).
