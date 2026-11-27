# RoMiddle escrow

This is the escrow behind [RoMiddle](https://romiddle.store), a marketplace for Roblox limiteds.

When you buy from a seller, your payment doesn't go to us or to the seller. It goes into this contract. A Chainlink workflow looks at Roblox's public inventory API and reports what it sees, and the contract pays out based on that. Nobody can pull money out of it or change an outcome, us included. The owner key can pause new orders right away. It can also change the order signer, the fee address and which Chainlink workflow the contract listens to, but each change only takes effect 2 days after it's announced on-chain, and none of them can move money that's already in there.

## How an order goes

1. Before you pay, we check that the seller still has the exact copy, that your inventory is public, and that you own a small limited to put in the trade (Roblox needs an item on both sides).
2. You pay into a deposit address made for your order. The order terms (price, both Roblox accounts, the exact copy, your refund address, the seller's payout address, the warranty) are fixed in that address before you send anything.
3. The seller's account sends the trade. You have 5 minutes to accept.
4. The contract follows what Roblox shows:
   - The copy is in your inventory: delivered.
   - Still with the seller (seen twice, 30 minutes apart): you get refunded.
   - Gone from both: you get refunded and the seller is flagged.
   - It left the seller but your inventory went private: the seller gets paid after 30 minutes.
5. With no warranty, the seller is paid as soon as delivery is confirmed. With a warranty (1, 3 or 7 days), the seller is paid when it ends.

Refunds lose only the network fee.

## What the warranty covers

Only Roblox reversing the trade. When Roblox reverses a trade, the item goes back to a past owner and the small item you traded comes back to you with no trade hold. A normal trade always puts a 2-day hold on it. So if, during the warranty, the item is gone from your inventory and your small item shows up again without a hold, you get your money back and the seller is flagged.

It doesn't cover a hacked or banned account, or you selling the item. If your inventory is private, nothing can be proven and the seller is paid when the warranty ends.

## Checks and fees

Every open order is checked once an hour. Something new gets written to the contract right away, at the next hourly check. If nothing changed, nothing is written, except one "still fine" note every 12 hours during a warranty, because a reversal only counts if your small item was seen missing within the last 44 hours.

Writing to the chain costs gas. You pay that as the network fee shown at checkout, so the price you see already covers the whole order.

## What's here

- `contracts/src/RoMiddleEscrow.sol`: the contract.
- `workflow/escrow-watch`: the Chainlink CRE workflow that reads open orders, checks Roblox and reports back.

## Build it yourself

Contract (needs [Foundry](https://getfoundry.sh)):

```
cd contracts
forge install OpenZeppelin/openzeppelin-contracts@v5.4.0 --no-git
forge build
```

The build settings are in `foundry.toml`. They leave out the metadata hash, so you get the same bytecode we deployed.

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

## Where it runs

BNB Chain testnet: [`0xE3e61AD9E4BE276b598a48E1811b5c23fDF68458`](https://testnet.bscscan.com/address/0xE3e61AD9E4BE276b598a48E1811b5c23fDF68458)

Testnet only for now. Mainnet comes after an outside audit.

## License

All rights reserved. This code is here so you can see how the escrow works and check it against the deployed contract. It can't be used, copied or reused anywhere else. See [LICENSE](LICENSE).
