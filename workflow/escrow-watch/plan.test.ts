import { describe, expect, test } from 'bun:test';

import { MIN_CALLS, encodeResult, parseResult, rotate, slotOf, spendBudget, visitOrder, worstCalls } from './plan';

import { STATE_ACTIVE, STATE_DELIVERED } from './report';

const limits = { maxItemPages: 2, maxFillerPages: 3 };

const A = (id: string) => ({ id, state: STATE_ACTIVE });

const D = (id: string) => ({ id, state: STATE_DELIVERED });

describe('node results', () => {
    test('round trip', () => {
        expect(parseResult(encodeResult({ seller: 2, buyer: 3, filler: 0 }, 4))).toEqual({ codes: { seller: 2, buyer: 3, filler: 0 }, calls: 4 });
        expect(parseResult(encodeResult(null, 1))).toEqual({ codes: null, calls: 1 });
    });
    test('anything else is refused', () => {
        for (const v of ['2,1,0', 'ok:4,1,0:2', 'ok:1,1,1', 'skip:', 'skip:-1', 'ok:1,1,1:9999', ''])
            expect(parseResult(v)).toBeNull();
    });
});

describe('visit order', () => {
    test('active orders first, each group rotated by the slot', () => {
        const orders = [D('d1'), A('a1'), D('d2'), A('a2'), A('a3')];
        expect(visitOrder(orders, 0n).map((o) => o.id)).toEqual(['a1', 'a2', 'a3', 'd1', 'd2']);
        expect(visitOrder(orders, 1n).map((o) => o.id)).toEqual(['a2', 'a3', 'a1', 'd2', 'd1']);
    });
    test('every order goes first within as many slots as there are orders', () => {
        const list = ['x', 'y', 'z'];
        const firsts = new Set([0n, 1n, 2n].map((s) => rotate(list, s)[0]));
        expect(firsts.size).toBe(3);
        expect(rotate([], 5n)).toEqual([]);
    });
    test('slots follow the cron interval', () => {
        expect(slotOf(1800000000n, 600)).toBe(3000000n);
    });
});

describe('request budget (CRE: 15 HTTP calls per execution)', () => {
    test('never hands out more than the budget, whatever the orders use', () => {
        const orders = Array.from({ length: 30 }, (_, i) => (i % 2 ? A(`a${i}`) : D(`d${i}`)));
        for (const used of ['all', 'two']) {
            let total = 0;
            const looked = spendBudget(orders, 15, limits, (o, allowance) => {
                const calls = used === 'all' ? allowance : Math.min(2, allowance);
                total += calls;
                return { codes: { seller: 0, buyer: 1, filler: 0 }, calls };
            });
            expect(total).toBeLessThanOrEqual(15);
            expect(looked.length).toBeGreaterThan(0);
        }
    });
    test('each order is capped at what it can need', () => {
        const seen: number[] = [];
        spendBudget([A('a'), D('d')], 15, limits, (_o, allowance) => { seen.push(allowance); return { codes: null, calls: 0 }; });
        expect(seen).toEqual([worstCalls(STATE_ACTIVE, limits), worstCalls(STATE_DELIVERED, limits)]);
    });
    test('no consensus counts the whole allowance as spent', () => {
        const allowances: number[] = [];
        spendBudget([A('a'), A('b'), A('c')], 13, limits, (_o, allowance) => { allowances.push(allowance); return null; });
        expect(allowances).toEqual([6, 6]);
        expect(MIN_CALLS).toBe(2);
    });
    test('a node claiming more than its allowance cannot overdraw the budget', () => {
        const allowances: number[] = [];
        spendBudget([A('a'), A('b')], 8, limits, (_o, allowance) => { allowances.push(allowance); return { codes: null, calls: 999 }; });
        expect(allowances).toEqual([6, 2]);
    });
});
