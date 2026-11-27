import { ed25519 } from '@noble/curves/ed25519.js';

import { sha256 } from '@noble/hashes/sha2.js';

const B58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz';

export function base58Decode(s: string): Uint8Array {
    let n = 0n;
    for (const ch of s) {
        const i = B58.indexOf(ch);
        if (i < 0)
            throw new Error('not base58');
        n = n * 58n + BigInt(i);
    }
    const out: number[] = [];
    while (n > 0n) {
        out.push(Number(n & 0xffn));
        n >>= 8n;
    }
    for (const ch of s) {
        if (ch !== '1')
            break;
        out.push(0);
    }
    return Uint8Array.from(out.reverse());
}

export function base58Encode(b: Uint8Array): string {
    let n = 0n;
    for (const x of b)
        n = (n << 8n) | BigInt(x);
    let s = '';
    while (n > 0n) {
        s = B58[Number(n % 58n)] + s;
        n /= 58n;
    }
    for (const x of b) {
        if (x !== 0)
            break;
        s = '1' + s;
    }
    return s;
}

function isOnCurve(bytes: Uint8Array): boolean {
    try {
        ed25519.ExtendedPoint.fromHex(bytes);
        return true;
    }
    catch {
        return false;
    }
}

export function findProgramAddress(seeds: Uint8Array[], programId: Uint8Array): Uint8Array {
    const tag = new TextEncoder().encode('ProgramDerivedAddress');
    for (let bump = 255; bump >= 0; bump--) {
        const parts = [...seeds, Uint8Array.of(bump), programId, tag];
        const all = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
        let at = 0;
        for (const p of parts) {
            all.set(p, at);
            at += p.length;
        }
        const hash = sha256(all);
        if (!isOnCurve(hash))
            return hash;
    }
    throw new Error('no program address found');
}

const utf8 = (s: string) => new TextEncoder().encode(s);

export const configAddress = (program: Uint8Array) => findProgramAddress([utf8('config')], program);

export const indexAddress = (program: Uint8Array) => findProgramAddress([utf8('index')], program);

export const orderAddress = (program: Uint8Array, orderId: Uint8Array) => findProgramAddress([utf8('order'), orderId], program);

export type SolOrder = {
    orderId: Uint8Array;
    state: number;
    fillerSeen: boolean;
    warranty: bigint;
    deliveredAt: bigint;
    lastNoFillerAt: bigint;
    notDeliveredSince: bigint;
    sellerRobloxId: bigint;
    buyerRobloxId: bigint;
    itemAssetId: bigint;
    itemUaid: bigint;
    fillerAssetId: bigint;
    fillerUaid: bigint;
};

const view = (b: Uint8Array) => new DataView(b.buffer, b.byteOffset, b.byteLength);

export function decodeIndex(data: Uint8Array): Uint8Array[] {
    if (data.length < 12)
        throw new Error('index account too short');
    const n = view(data).getUint32(8, true);
    if (n > 64 || data.length < 12 + n * 32)
        throw new Error('index account malformed');
    const ids: Uint8Array[] = [];
    for (let i = 0; i < n; i++)
        ids.push(data.slice(12 + i * 32, 12 + (i + 1) * 32));
    return ids;
}

export const ORDER_LEN = 273;

export function decodeOrder(data: Uint8Array): SolOrder {
    if (data.length < ORDER_LEN)
        throw new Error('order account too short');
    const v = view(data);
    const u64 = (o: number) => v.getBigUint64(o, true);
    return {
        orderId: data.slice(8, 40),
        state: data[40],
        fillerSeen: data[41] === 1,
        warranty: BigInt(v.getUint32(44, true)),
        deliveredAt: v.getBigInt64(56, true),
        lastNoFillerAt: v.getBigInt64(96, true),
        notDeliveredSince: v.getBigInt64(80, true),
        sellerRobloxId: u64(224),
        buyerRobloxId: u64(232),
        itemAssetId: u64(240),
        itemUaid: u64(248),
        fillerAssetId: u64(256),
        fillerUaid: u64(264),
    };
}

export function encodeObservation(o: {
    networkId: number;
    observedAt: bigint;
    orderId: Uint8Array;
    seller: number;
    buyer: number;
    filler: number;
}): Uint8Array {
    const out = new Uint8Array(44);
    out[0] = o.networkId;
    view(out).setBigInt64(1, o.observedAt, true);
    out.set(o.orderId, 9);
    out[41] = o.seller;
    out[42] = o.buyer;
    out[43] = o.filler;
    return out;
}
