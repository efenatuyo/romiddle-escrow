import { CronCapability, Runner, SolanaClient, consensusIdenticalAggregation, getNetwork, handler, prepareSolanaReportRequest, encodeForwarderReport, calculateAccountsHash, solanaAccountMeta, bytesToHex, SolanaTxStatus, type Runtime, } from '@chainlink/cre-sdk';

import { z } from 'zod';

import { observeOrder } from './lookup';

import { STATE_ACTIVE, STATE_DELIVERED, shouldReport } from './report';

import { parseResult, rotate, slotOf, spendBudget, visitOrder } from './plan';

import { base58Decode, configAddress, decodeIndex, decodeOrder, encodeObservation, findProgramAddress, indexAddress, orderAddress, type SolOrder, } from './solana';

const BASE58 = /^[1-9A-HJ-NP-Za-km-z]{32,44}$/;

const ROBLOX_BASE = /^https:\/\/inventory\.roblox\.com$/;

const shared = {
    schedule: z.string().min(11),
    solanaChainSelectorName: z.enum(['solana-devnet', 'solana-mainnet']),
    programId: z.string().regex(BASE58),
    forwarderProgramId: z.string().regex(BASE58),
    forwarderState: z.string().regex(BASE58),
    networkId: z.number().int().min(1).max(255),
    robloxInventoryBase: z.string().regex(ROBLOX_BASE),
    chainReadBudget: z.number().int().min(2).max(15),
    httpBudget: z.number().int().min(2).max(15),
    slotSeconds: z.number().int().min(30).max(86400),
    maxItemPages: z.number().int().min(1).max(5),
    maxFillerPages: z.number().int().min(1).max(10),
    heartbeatHours: z.number().int().min(1).max(40),
};

const configSchema = z.discriminatedUnion('mode', [
    z.object({ mode: z.literal('local-simulation'), ...shared }).strict(),
    z.object({ mode: z.literal('production'), computeLimit: z.number().int().min(10000).max(1400000), ...shared }).strict(),
]);

type Config = z.infer<typeof configSchema>;

const B64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';

function base64(b: Uint8Array): string {
    let out = '';
    for (let i = 0; i < b.length; i += 3) {
        const n = (b[i] << 16) | ((b[i + 1] ?? 0) << 8) | (b[i + 2] ?? 0);
        out += B64[(n >> 18) & 63] + B64[(n >> 12) & 63] + (i + 1 < b.length ? B64[(n >> 6) & 63] : '=') + (i + 2 < b.length ? B64[n & 63] : '=');
    }
    return out;
}

function startRead(runtime: Runtime<Config>, client: SolanaClient, address: Uint8Array) {
    return client.getAccountInfoWithOpts(runtime, {
        account: base64(address),
        opts: { encoding: 'ENCODING_TYPE_BASE64', commitment: 'COMMITMENT_TYPE_FINALIZED' },
    });
}

function rawData(reply: ReturnType<ReturnType<typeof startRead>['result']>): Uint8Array {
    const body = reply.value?.data?.body;
    if (!body || body.case !== 'raw')
        throw new Error('account has no raw data');
    return body.value;
}

const onCron = (runtime: Runtime<Config>): string => {
    const cfg = runtime.config;
    const network = getNetwork({ chainFamily: 'solana', chainSelectorName: cfg.solanaChainSelectorName });
    if (!network)
        throw new Error(`Unknown chain selector name: ${cfg.solanaChainSelectorName}`);
    const client = new SolanaClient(network.chainSelector.selector);
    const program = base58Decode(cfg.programId);
    const config = configAddress(program);
    const forwarderState = base58Decode(cfg.forwarderState);
    const forwarderAuthority = findProgramAddress([new TextEncoder().encode('forwarder'), forwarderState, program], base58Decode(cfg.forwarderProgramId));
    const observedAt = BigInt(Math.floor(runtime.now().getTime() / 1000));
    const slot = slotOf(observedAt, cfg.slotSeconds);
    const allIds = decodeIndex(rawData(startRead(runtime, client, indexAddress(program)).result()));
    const ids = rotate(allIds, slot).slice(0, cfg.chainReadBudget - 1);
    const reads = ids.map((id) => {
        const address = orderAddress(program, id);
        return { id, address, pending: startRead(runtime, client, address) };
    });
    const orders: {
        id: Uint8Array;
        address: Uint8Array;
        order: SolOrder;
        state: number;
    }[] = [];
    for (const { id, address, pending } of reads) {
        const order = decodeOrder(rawData(pending.result()));
        if (order.state === STATE_ACTIVE || (order.state === STATE_DELIVERED && observedAt <= order.deliveredAt + order.warranty)) {
            orders.push({ id, address, order, state: order.state });
        }
    }
    const looked = spendBudget(visitOrder(orders, slot), cfg.httpBudget, cfg, (entry, allowance) => {
        const o = entry.order;
        try {
            return parseResult(runtime.runInNodeMode(observeOrder, consensusIdenticalAggregation<string>())(String(o.state), o.sellerRobloxId.toString(), o.buyerRobloxId.toString(), o.itemAssetId.toString(), o.itemUaid.toString(), o.fillerAssetId.toString(), o.fillerUaid.toString(), String(allowance)).result());
        }
        catch (e) {
            runtime.log(`order ${bytesToHex(entry.id)}: no consensus this run (${String(e)})`);
            return null;
        }
    });
    let written = 0;
    let skipped = allIds.length - looked.length;
    const txs: string[] = [];
    looked.forEach(({ order: entry, codes }) => {
        const { id, address, order } = entry;
        if (!codes || !shouldReport(order, codes, observedAt, BigInt(cfg.heartbeatHours) * 3600n)) {
            skipped += 1;
            return;
        }
        runtime.log(`order ${bytesToHex(id)}: seller=${codes.seller} buyer=${codes.buyer} filler=${codes.filler}`);
        const payload = encodeObservation({ networkId: cfg.networkId, observedAt, orderId: id, ...codes });
        if (cfg.mode === 'local-simulation') {
            runtime.log(`local-simulation report: ${bytesToHex(payload)}`);
            skipped += 1;
            return;
        }
        const accounts = [solanaAccountMeta(forwarderState, false), solanaAccountMeta(forwarderAuthority, false), solanaAccountMeta(config, false), solanaAccountMeta(address, true)];
        const envelope = encodeForwarderReport({ accountHash: calculateAccountsHash(accounts), payload });
        const report = runtime.report(prepareSolanaReportRequest(envelope)).result();
        const result = client.writeReport(runtime, {
            remainingAccounts: accounts as never,
            receiver: program as never,
            computeConfig: { computeLimit: cfg.computeLimit },
            report,
        }).result();
        if (result.txStatus !== SolanaTxStatus.SUCCESS)
            throw new Error(result.errorMessage ?? `write status ${result.txStatus}`);
        written += 1;
        if (result.txSignature)
            txs.push(bytesToHex(result.txSignature));
    });
    return JSON.stringify({ mode: cfg.mode, observedAt: observedAt.toString(), openOrders: allIds.length, read: orders.length, looked: looked.length, written, skipped, txs });
};

export const initWorkflow = (config: Config) => [
    handler(new CronCapability().trigger({ schedule: config.schedule }), onCron),
];

export async function main() {
    const runner = await Runner.newRunner<Config>({ configSchema });
    await runner.run(initWorkflow);
}
