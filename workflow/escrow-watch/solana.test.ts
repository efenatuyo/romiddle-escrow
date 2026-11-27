import { describe, expect, test } from 'bun:test';

import { base58Decode, base58Encode, configAddress, decodeIndex, decodeOrder, encodeObservation, indexAddress, orderAddress, ORDER_LEN } from './solana';

const PROGRAM = 'DkV2kEcTwyJE2CPt1XwfsqZRYLyCKm3HMdzfWGo9ktcz';

describe('program addresses', () => {
    const p = base58Decode(PROGRAM);
    test('config', () => expect(base58Encode(configAddress(p))).toBe('GN5qyJt5cpJbzBzyotMZiBKGuWznX66TcQZdtRAAuo2g'));
    test('index', () => expect(base58Encode(indexAddress(p))).toBe('2u6kJGYPzLsJhYGA6EzALA6rBpaPMfEaSVvCsqc3uwwx'));
    test('order', () => expect(base58Encode(orderAddress(p, new Uint8Array(32).fill(1)))).toBe('E18JGWbGT7htLWecxPEFTiKp3xcH5xcMqYwWMnGaBBj2'));
    test('base58 round trip', () => expect(base58Encode(base58Decode(PROGRAM))).toBe(PROGRAM));
});

describe('account layouts', () => {
    test('index', () => {
        const d = new Uint8Array(8 + 4 + 64 * 32);
        new DataView(d.buffer).setUint32(8, 2, true);
        d.fill(7, 12, 44);
        d.fill(9, 44, 76);
        const ids = decodeIndex(d);
        expect(ids.length).toBe(2);
        expect(ids[1][0]).toBe(9);
    });
    test('index with a bad count is rejected', () => {
        const d = new Uint8Array(12);
        new DataView(d.buffer).setUint32(8, 65, true);
        expect(() => decodeIndex(d)).toThrow();
    });
    test('order fields sit at the Rust offsets', () => {
        const d = new Uint8Array(ORDER_LEN);
        const v = new DataView(d.buffer);
        d[40] = 2;
        d[41] = 1;
        v.setUint32(44, 86400, true);
        v.setBigInt64(56, 1234n, true);
        v.setBigInt64(96, 5678n, true);
        v.setBigUint64(224, 11n, true);
        v.setBigUint64(232, 22n, true);
        v.setBigUint64(240, 33n, true);
        v.setBigUint64(248, 44n, true);
        v.setBigUint64(256, 55n, true);
        v.setBigUint64(264, 66n, true);
        const o = decodeOrder(d);
        expect(o).toMatchObject({ state: 2, fillerSeen: true, warranty: 86400n, deliveredAt: 1234n, lastNoFillerAt: 5678n,
            sellerRobloxId: 11n, buyerRobloxId: 22n, itemAssetId: 33n, itemUaid: 44n, fillerAssetId: 55n, fillerUaid: 66n });
    });
});

test('observation is 44 Borsh bytes', () => {
    const b = encodeObservation({ networkId: 3, observedAt: 99n, orderId: new Uint8Array(32).fill(5), seller: 1, buyer: 2, filler: 3 });
    expect(b.length).toBe(44);
    expect(b[0]).toBe(3);
    expect(new DataView(b.buffer).getBigInt64(1, true)).toBe(99n);
    expect([b[9], b[40], b[41], b[42], b[43]]).toEqual([5, 5, 1, 2, 3]);
});
