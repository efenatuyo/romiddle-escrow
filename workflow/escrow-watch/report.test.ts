import { describe, expect, test } from 'bun:test';

import { STATE_ACTIVE, STATE_DELIVERED, shouldReport } from './report';

import { FILLER_ABSENT, FILLER_BACK_HELD, FILLER_BACK_UNHELD, FILLER_UNKNOWN, ITEM_HAS, ITEM_HIDDEN, ITEM_NONE, ITEM_UNKNOWN } from './roblox';

const H = 3600n;

const now = 1800000000n;

const heartbeat = 12n * H;

const active = { state: STATE_ACTIVE, fillerSeen: false, lastNoFillerAt: 0n, notDeliveredSince: 0n };

const warranty = (over = {}) => ({ state: STATE_DELIVERED, fillerSeen: false, lastNoFillerAt: now - H, notDeliveredSince: 0n, ...over });

describe('what gets written', () => {
    test('active orders: every sighting', () => {
        expect(shouldReport(active, { seller: ITEM_HAS, buyer: ITEM_NONE, filler: FILLER_UNKNOWN }, now, heartbeat)).toBe(true);
        expect(shouldReport(active, { seller: ITEM_NONE, buyer: ITEM_HIDDEN, filler: FILLER_UNKNOWN }, now, heartbeat)).toBe(true);
    });
    test('warranty, the copy back at the seller: written, and so is what stops that clock', () => {
        expect(shouldReport(warranty(), { seller: ITEM_HAS, buyer: ITEM_NONE, filler: FILLER_ABSENT }, now, heartbeat)).toBe(true);
        expect(shouldReport(warranty(), { seller: ITEM_HAS, buyer: ITEM_HIDDEN, filler: FILLER_UNKNOWN }, now, heartbeat)).toBe(true);
        const quiet = { seller: ITEM_NONE, buyer: ITEM_HAS, filler: FILLER_ABSENT };
        expect(shouldReport(warranty(), quiet, now, heartbeat)).toBe(false);
        expect(shouldReport(warranty({ notDeliveredSince: now - H }), quiet, now, heartbeat)).toBe(true);
    });
    test('warranty, buyer hidden: nothing to write', () => {
        expect(shouldReport(warranty(), { seller: ITEM_UNKNOWN, buyer: ITEM_HIDDEN, filler: FILLER_BACK_UNHELD }, now, heartbeat)).toBe(false);
    });
    test('nothing readable at all: never', () => {
        expect(shouldReport(active, { seller: ITEM_UNKNOWN, buyer: ITEM_UNKNOWN, filler: FILLER_UNKNOWN }, now, heartbeat)).toBe(false);
    });
    test('warranty, quiet: only the 12-hour check-in', () => {
        const quiet = { seller: ITEM_NONE, buyer: ITEM_HAS, filler: FILLER_ABSENT };
        expect(shouldReport(warranty(), quiet, now, heartbeat)).toBe(false);
        expect(shouldReport(warranty({ lastNoFillerAt: now - 11n * H }), quiet, now, heartbeat)).toBe(false);
        expect(shouldReport(warranty({ lastNoFillerAt: now - 12n * H }), quiet, now, heartbeat)).toBe(true);
    });
    test('warranty, the filler comes back: at once, but only the first time', () => {
        for (const filler of [FILLER_BACK_HELD, FILLER_BACK_UNHELD]) {
            expect(shouldReport(warranty(), { seller: ITEM_UNKNOWN, buyer: ITEM_NONE, filler }, now, heartbeat)).toBe(true);
            expect(shouldReport(warranty({ fillerSeen: true }), { seller: ITEM_UNKNOWN, buyer: ITEM_NONE, filler }, now, heartbeat)).toBe(false);
        }
    });
    test('warranty, buyer private or filler unreadable: nothing to write', () => {
        expect(shouldReport(warranty(), { seller: ITEM_NONE, buyer: ITEM_UNKNOWN, filler: FILLER_BACK_UNHELD }, now, heartbeat)).toBe(false);
        expect(shouldReport(warranty(), { seller: ITEM_NONE, buyer: ITEM_HAS, filler: FILLER_UNKNOWN }, now, heartbeat)).toBe(false);
    });
    test('finished orders: never', () => {
        expect(shouldReport({ ...active, state: 3 }, { seller: ITEM_HAS, buyer: ITEM_NONE, filler: FILLER_ABSENT }, now, heartbeat)).toBe(false);
    });
});
