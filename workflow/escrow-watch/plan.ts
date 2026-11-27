import { STATE_ACTIVE, STATE_DELIVERED } from './report';

export type Limits = {
    maxItemPages: number;
    maxFillerPages: number;
};

export function worstCalls(state: number, l: Limits): number {
    if (state === STATE_ACTIVE)
        return 3 * l.maxItemPages;
    return 3 * l.maxItemPages + l.maxFillerPages;
}

export const MIN_CALLS = 2;

export function rotate<T>(list: T[], slot: bigint): T[] {
    if (list.length === 0)
        return [];
    const k = Number(slot % BigInt(list.length));
    return [...list.slice(k), ...list.slice(0, k)];
}

export function visitOrder<T extends {
    state: number;
}>(orders: T[], slot: bigint): T[] {
    return [
        ...rotate(orders.filter((o) => o.state === STATE_ACTIVE), slot),
        ...rotate(orders.filter((o) => o.state === STATE_DELIVERED), slot),
    ];
}

export function slotOf(observedAt: bigint, slotSeconds: number): bigint {
    return observedAt / BigInt(Math.max(1, slotSeconds));
}

export type Codes = {
    seller: number;
    buyer: number;
    filler: number;
};

export type NodeResult = {
    codes: Codes | null;
    calls: number;
};

export function encodeResult(codes: Codes | null, calls: number): string {
    return codes ? `ok:${codes.seller},${codes.buyer},${codes.filler}:${calls}` : `skip:${calls}`;
}

export function parseResult(value: string): NodeResult | null {
    const ok = /^ok:([0-3]),([0-3]),([0-3]):([0-9]{1,3})$/.exec(value);
    if (ok)
        return { codes: { seller: Number(ok[1]), buyer: Number(ok[2]), filler: Number(ok[3]) }, calls: Number(ok[4]) };
    const skip = /^skip:([0-9]{1,3})$/.exec(value);
    if (skip)
        return { codes: null, calls: Number(skip[1]) };
    return null;
}

export function spendBudget<T extends {
    state: number;
}>(ordered: T[], budget: number, limits: Limits, look: (order: T, allowance: number) => NodeResult | null): {
    order: T;
    codes: Codes | null;
}[] {
    const out: {
        order: T;
        codes: Codes | null;
    }[] = [];
    let left = budget;
    for (const order of ordered) {
        if (left < MIN_CALLS)
            break;
        const allowance = Math.min(left, worstCalls(order.state, limits));
        const r = look(order, allowance);
        left -= r ? Math.min(Math.max(r.calls, 0), allowance) : allowance;
        out.push({ order, codes: r ? r.codes : null });
    }
    return out;
}
