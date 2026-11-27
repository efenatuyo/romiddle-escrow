import { CronCapability, EVMClient, HTTPClient, LAST_FINALIZED_BLOCK_NUMBER, Runner, TxStatus, bytesToHex, consensusIdenticalAggregation, encodeCallMsg, getNetwork, handler, prepareReportRequest, text, type NodeRuntime, type Runtime, } from '@chainlink/cre-sdk';

import { decodeFunctionResult, encodeAbiParameters, encodeFunctionData, parseAbiParameters, zeroAddress, type Address, type Hex, } from 'viem';

import { z } from 'zod';

import { escrowAbi } from './contracts/escrowAbi';

import { FILLER_ABSENT, FILLER_UNKNOWN, ITEM_HAS, ITEM_NONE, ITEM_UNKNOWN, holdVerdict, itemVerdict, parseCollectiblesPage, parseItemsPage, type CollectiblesPage, type ItemsPage, } from './roblox';

import { STATE_ACTIVE, STATE_DELIVERED, shouldReport } from './report';

const ADDRESS = /^0x[0-9a-fA-F]{40}$/;

const DECIMAL = /^[1-9][0-9]*$/;

const ROBLOX_BASE = /^https:\/\/inventory\.roblox\.com$/;

const shared = {
    schedule: z.string().min(11),
    chainSelectorName: z.string().min(1),
    chainId: z.string().regex(DECIMAL),
    escrowAddress: z.string().regex(ADDRESS),
    robloxInventoryBase: z.string().regex(ROBLOX_BASE),
    maxOrders: z.number().int().min(1).max(40),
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

function getPage(node: NodeRuntime<Config>, url: string): {
    status: number;
    body: string;
} {
    try {
        const response = new HTTPClient().sendRequest(node, { url, method: 'GET' }).result();
        return { status: response.statusCode, body: text(response) };
    }
    catch {
        return { status: 0, body: '' };
    }
}

function lookupItem(node: NodeRuntime<Config>, userId: string, assetId: string, uaid: string): number {
    const base = `${node.config.robloxInventoryBase}/v1/users/${userId}/items/Asset/${assetId}?limit=100`;
    const pages: ItemsPage[] = [];
    let cursor: string | null = null;
    for (let i = 0; i < node.config.maxItemPages; i++) {
        const page = parseItemsPage(getPage(node, cursor ? `${base}&cursor=${encodeURIComponent(cursor)}` : base));
        pages.push(page);
        if (page.kind !== 'ok')
            return ITEM_UNKNOWN;
        if (page.uaids.includes(uaid))
            return ITEM_HAS;
        cursor = page.next;
        if (cursor === null)
            break;
    }
    return itemVerdict(pages, uaid, cursor !== null);
}

function lookupFiller(node: NodeRuntime<Config>, buyerId: string, assetId: string, uaid: string): number {
    const at = lookupItem(node, buyerId, assetId, uaid);
    if (at === ITEM_NONE)
        return FILLER_ABSENT;
    if (at !== ITEM_HAS)
        return FILLER_UNKNOWN;
    const base = `${node.config.robloxInventoryBase}/v1/users/${buyerId}/assets/collectibles?limit=100`;
    const pages: CollectiblesPage[] = [];
    let cursor: string | null = null;
    for (let i = 0; i < node.config.maxFillerPages; i++) {
        const page = parseCollectiblesPage(getPage(node, cursor ? `${base}&cursor=${encodeURIComponent(cursor)}` : base));
        pages.push(page);
        if (page.kind !== 'ok' || page.items.some((x) => x.uaid === uaid))
            break;
        cursor = page.next;
        if (cursor === null)
            break;
    }
    return holdVerdict(pages, uaid);
}

const observeOrder = (node: NodeRuntime<Config>, state: string, sellerId: string, buyerId: string, itemAssetId: string, itemUaid: string, fillerAssetId: string, fillerUaid: string): string => {
    const seller = lookupItem(node, sellerId, itemAssetId, itemUaid);
    const buyer = lookupItem(node, buyerId, itemAssetId, itemUaid);
    let filler = FILLER_UNKNOWN;
    const needFiller = (state === String(STATE_ACTIVE) && buyer === ITEM_HAS)
        || (state === String(STATE_DELIVERED) && buyer !== ITEM_UNKNOWN);
    if (needFiller)
        filler = lookupFiller(node, buyerId, fillerAssetId, fillerUaid);
    return `${seller},${buyer},${filler}`;
};

type OpenOrder = {
    id: Hex;
    state: number;
    fillerSeen: boolean;
    lastNoFillerAt: bigint;
    warranty: bigint;
    deliveredAt: bigint;
    sellerRobloxId: bigint;
    buyerRobloxId: bigint;
    itemAssetId: bigint;
    itemUaid: bigint;
    fillerAssetId: bigint;
    fillerUaid: bigint;
};

function readOpenOrders(runtime: Runtime<Config>, client: EVMClient): OpenOrder[] {
    const reply = client.callContract(runtime, {
        call: encodeCallMsg({
            from: zeroAddress,
            to: runtime.config.escrowAddress as Address,
            data: encodeFunctionData({ abi: escrowAbi, functionName: 'openOrders', args: [0n, BigInt(runtime.config.maxOrders)] }),
        }),
        blockNumber: LAST_FINALIZED_BLOCK_NUMBER,
    }).result();
    const [ids, list] = decodeFunctionResult({ abi: escrowAbi, functionName: 'openOrders', data: bytesToHex(reply.data) });
    if (ids.length !== list.length)
        throw new Error('openOrders returned mismatched arrays');
    return ids.map((id, i) => ({
        id,
        state: Number(list[i].state),
        fillerSeen: Boolean(list[i].fillerSeen),
        lastNoFillerAt: BigInt(list[i].lastNoFillerAt),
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

function parseCodes(value: string): {
    seller: number;
    buyer: number;
    filler: number;
} | null {
    const m = /^([0-2]),([0-2]),([0-3])$/.exec(value);
    if (!m)
        return null;
    return { seller: Number(m[1]), buyer: Number(m[2]), filler: Number(m[3]) };
}

const onCron = (runtime: Runtime<Config>): string => {
    const cfg = runtime.config;
    const network = getNetwork({ chainFamily: 'evm', chainSelectorName: cfg.chainSelectorName });
    if (!network)
        throw new Error(`Unknown chain selector name: ${cfg.chainSelectorName}`);
    const client = new EVMClient(network.chainSelector.selector);
    const observedAt = BigInt(Math.floor(runtime.now().getTime() / 1000));
    const orders = readOpenOrders(runtime, client).filter((o) => {
        if (o.state === STATE_ACTIVE)
            return true;
        return o.state === STATE_DELIVERED && observedAt <= o.deliveredAt + o.warranty;
    });
    const pending = orders.map((o) => runtime.runInNodeMode(observeOrder, consensusIdenticalAggregation<string>())(String(o.state), o.sellerRobloxId.toString(), o.buyerRobloxId.toString(), o.itemAssetId.toString(), o.itemUaid.toString(), o.fillerAssetId.toString(), o.fillerUaid.toString()));
    const observations: Observation[] = [];
    let skipped = 0;
    pending.forEach((p, i) => {
        let codes: ReturnType<typeof parseCodes> = null;
        try {
            codes = parseCodes(p.result());
        }
        catch (e) {
            runtime.log(`order ${orders[i].id}: no consensus this run (${String(e)})`);
        }
        if (!codes) {
            skipped += 1;
            return;
        }
        if (!shouldReport(orders[i], codes, observedAt, BigInt(cfg.heartbeatHours) * 3600n)) {
            skipped += 1;
            return;
        }
        observations.push({ orderId: orders[i].id, ...codes });
    });
    for (const ob of observations) {
        runtime.log(`order ${ob.orderId}: seller=${ob.seller} buyer=${ob.buyer} filler=${ob.filler}`);
    }
    const summary = {
        mode: cfg.mode,
        observedAt: observedAt.toString(),
        openOrders: orders.length,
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
