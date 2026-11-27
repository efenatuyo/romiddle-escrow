import { CronCapability, EVMClient, LAST_FINALIZED_BLOCK_NUMBER, Runner, TxStatus, bytesToHex, consensusIdenticalAggregation, encodeCallMsg, getNetwork, handler, prepareReportRequest, type Runtime, } from '@chainlink/cre-sdk';

import { decodeFunctionResult, encodeAbiParameters, encodeFunctionData, parseAbiParameters, zeroAddress, type Address, type Hex, } from 'viem';

import { z } from 'zod';

import { escrowAbi } from './contracts/escrowAbi';

import { STATE_ACTIVE, STATE_DELIVERED, shouldReport } from './report';

import { observeOrder } from './lookup';

import { parseResult, slotOf, spendBudget, visitOrder } from './plan';

const ADDRESS = /^0x[0-9a-fA-F]{40}$/;

const DECIMAL = /^[1-9][0-9]*$/;

const ROBLOX_BASE = /^https:\/\/inventory\.roblox\.com$/;

const shared = {
    schedule: z.string().min(11),
    chainSelectorName: z.string().min(1),
    chainId: z.string().regex(DECIMAL),
    escrowAddress: z.string().regex(ADDRESS),
    robloxInventoryBase: z.string().regex(ROBLOX_BASE),
    readPageSize: z.number().int().min(1).max(40),
    chainReadBudget: z.number().int().min(2).max(15),
    httpBudget: z.number().int().min(2).max(15),
    slotSeconds: z.number().int().min(30).max(86400),
    maxItemPages: z.number().int().min(1).max(5),
    maxFillerPages: z.number().int().min(1).max(10),
    heartbeatHours: z.number().int().min(1).max(40),
};

const configSchema = z.discriminatedUnion('mode', [
    z.object({ mode: z.literal('local-simulation'), ...shared }).strict(),
    z.object({ mode: z.literal('production'), gasLimit: z.string().regex(DECIMAL), ...shared }).strict(),
]);

type Config = z.infer<typeof configSchema>;

type Observation = {
    orderId: Hex;
    seller: number;
    buyer: number;
    filler: number;
};

type OpenOrder = {
    id: Hex;
    state: number;
    fillerSeen: boolean;
    lastNoFillerAt: bigint;
    notDeliveredSince: bigint;
    warranty: bigint;
    deliveredAt: bigint;
    sellerRobloxId: bigint;
    buyerRobloxId: bigint;
    itemAssetId: bigint;
    itemUaid: bigint;
    fillerAssetId: bigint;
    fillerUaid: bigint;
};

function call(runtime: Runtime<Config>, client: EVMClient, data: Hex) {
    return client.callContract(runtime, {
        call: encodeCallMsg({ from: zeroAddress, to: runtime.config.escrowAddress as Address, data }),
        blockNumber: LAST_FINALIZED_BLOCK_NUMBER,
    });
}

function decodePage(data: Uint8Array): OpenOrder[] {
    const [ids, list] = decodeFunctionResult({ abi: escrowAbi, functionName: 'openOrders', data: bytesToHex(data) });
    if (ids.length !== list.length)
        throw new Error('openOrders returned mismatched arrays');
    return ids.map((id, i) => ({
        id,
        state: Number(list[i].state),
        fillerSeen: Boolean(list[i].fillerSeen),
        lastNoFillerAt: BigInt(list[i].lastNoFillerAt),
        notDeliveredSince: BigInt(list[i].notDeliveredSince),
        warranty: BigInt(list[i].warranty),
        deliveredAt: BigInt(list[i].deliveredAt),
        sellerRobloxId: BigInt(list[i].sellerRobloxId),
        buyerRobloxId: BigInt(list[i].buyerRobloxId),
        itemAssetId: BigInt(list[i].itemAssetId),
        itemUaid: BigInt(list[i].itemUaid),
        fillerAssetId: BigInt(list[i].fillerAssetId),
        fillerUaid: BigInt(list[i].fillerUaid),
    }));
}

function readOpenOrders(runtime: Runtime<Config>, client: EVMClient, slot: bigint): OpenOrder[] {
    const cfg = runtime.config;
    const countReply = call(runtime, client, encodeFunctionData({ abi: escrowAbi, functionName: 'openCount' })).result();
    const count = decodeFunctionResult({ abi: escrowAbi, functionName: 'openCount', data: bytesToHex(countReply.data) }) as bigint;
    const size = BigInt(cfg.readPageSize);
    const pages = (count + size - 1n) / size;
    if (pages === 0n)
        return [];
    const maxPages = BigInt(cfg.chainReadBudget - 1);
    const readable = pages < maxPages ? pages : maxPages;
    const first = pages > readable ? slot % pages : 0n;
    const pending: ReturnType<typeof call>[] = [];
    for (let i = 0n; i < readable; i++) {
        const offset = ((first + i) % pages) * size;
        pending.push(call(runtime, client, encodeFunctionData({ abi: escrowAbi, functionName: 'openOrders', args: [offset, size] })));
    }
    const seen = new Set<string>();
    const out: OpenOrder[] = [];
    for (const p of pending) {
        for (const o of decodePage(p.result().data)) {
            if (seen.has(o.id))
                continue;
            seen.add(o.id);
            out.push(o);
        }
    }
    return out;
}

const onCron = (runtime: Runtime<Config>): string => {
    const cfg = runtime.config;
    const network = getNetwork({ chainFamily: 'evm', chainSelectorName: cfg.chainSelectorName });
    if (!network)
        throw new Error(`Unknown chain selector name: ${cfg.chainSelectorName}`);
    const client = new EVMClient(network.chainSelector.selector);
    const observedAt = BigInt(Math.floor(runtime.now().getTime() / 1000));
    const slot = slotOf(observedAt, cfg.slotSeconds);
    const orders = readOpenOrders(runtime, client, slot).filter((o) => {
        if (o.state === STATE_ACTIVE)
            return true;
        return o.state === STATE_DELIVERED && observedAt <= o.deliveredAt + o.warranty;
    });
    const looked = spendBudget(visitOrder(orders, slot), cfg.httpBudget, cfg, (o, allowance) => {
        try {
            const value = runtime.runInNodeMode(observeOrder, consensusIdenticalAggregation<string>())(String(o.state), o.sellerRobloxId.toString(), o.buyerRobloxId.toString(), o.itemAssetId.toString(), o.itemUaid.toString(), o.fillerAssetId.toString(), o.fillerUaid.toString(), String(allowance)).result();
            return parseResult(value);
        }
        catch (e) {
            runtime.log(`order ${o.id}: no consensus this run (${String(e)})`);
            return null;
        }
    });
    const observations: Observation[] = [];
    let skipped = orders.length - looked.length;
    for (const { order, codes } of looked) {
        if (!codes || !shouldReport(order, codes, observedAt, BigInt(cfg.heartbeatHours) * 3600n)) {
            skipped += 1;
            continue;
        }
        observations.push({ orderId: order.id, ...codes });
    }
    for (const ob of observations) {
        runtime.log(`order ${ob.orderId}: seller=${ob.seller} buyer=${ob.buyer} filler=${ob.filler}`);
    }
    const summary = {
        mode: cfg.mode,
        observedAt: observedAt.toString(),
        openOrders: orders.length,
        looked: looked.length,
        observed: observations.length,
        skipped,
    };
    if (observations.length === 0)
        return JSON.stringify({ ...summary, wrote: false });
    const encoded = encodeAbiParameters(parseAbiParameters('uint256, address, uint64, (bytes32 orderId, uint8 seller, uint8 buyer, uint8 filler)[]'), [BigInt(cfg.chainId), cfg.escrowAddress as Address, observedAt, observations]);
    if (cfg.mode === 'local-simulation') {
        runtime.log(`local-simulation report: ${encoded}`);
        return JSON.stringify({ ...summary, wrote: false, report: encoded });
    }
    const report = runtime.report(prepareReportRequest(encoded)).result();
    const result = client.writeReport(runtime, {
        receiver: cfg.escrowAddress,
        report,
        gasConfig: { gasLimit: cfg.gasLimit },
    }).result();
    if (result.txStatus !== TxStatus.SUCCESS) {
        throw new Error(result.errorMessage ?? `write status ${result.txStatus}`);
    }
    if (!result.txHash)
        throw new Error('write succeeded without a transaction hash');
    return JSON.stringify({ ...summary, wrote: true, tx: bytesToHex(result.txHash) });
};

export const initWorkflow = (config: Config) => [
    handler(new CronCapability().trigger({ schedule: config.schedule }), onCron),
];

export async function main() {
    const runner = await Runner.newRunner<Config>({ configSchema });
    await runner.run(initWorkflow);
}
