import { FILLER_ABSENT, FILLER_BACK_HELD, FILLER_BACK_UNHELD, ITEM_HAS, ITEM_HIDDEN, ITEM_NONE, ITEM_UNKNOWN } from './roblox';

export const STATE_ACTIVE = 1;

export const STATE_DELIVERED = 2;

export type OrderView = {
    state: number;
    fillerSeen: boolean;
    lastNoFillerAt: bigint;
    notDeliveredSince: bigint;
};

export type Codes = {
    seller: number;
    buyer: number;
    filler: number;
};

export function shouldReport(order: OrderView, codes: Codes, nowS: bigint, heartbeatS: bigint): boolean {
    if (codes.seller === ITEM_UNKNOWN && codes.buyer === ITEM_UNKNOWN)
        return false;
    if (order.state === STATE_ACTIVE)
        return true;
    if (order.state !== STATE_DELIVERED)
        return false;
    if (codes.seller === ITEM_HAS && codes.buyer !== ITEM_HAS)
        return true;
    if (order.notDeliveredSince !== 0n && codes.seller === ITEM_NONE)
        return true;
    if (codes.buyer === ITEM_UNKNOWN || codes.buyer === ITEM_HIDDEN)
        return false;
    if (codes.filler === FILLER_BACK_HELD || codes.filler === FILLER_BACK_UNHELD)
        return !order.fillerSeen;
    if (codes.filler === FILLER_ABSENT)
        return nowS - order.lastNoFillerAt >= heartbeatS;
    return false;
}
