import { describe, expect, test } from 'bun:test';

import { FILLER_BACK_HELD, FILLER_BACK_UNHELD, FILLER_UNKNOWN, ITEM_HAS, ITEM_NONE, ITEM_UNKNOWN, holdVerdict, idString, itemVerdict, parseCollectiblesPage, parseItemsPage, } from './roblox';

const SELLER_HAS = '{"previousPageCursor":null,"nextPageCursor":null,"data":[{"id":1193534,"name":"Halloween Lorebook One","type":"Asset","instanceId":314736}]}';

const EMPTY = '{"previousPageCursor":null,"nextPageCursor":null,"data":[]}';

const PRIVATE = '{"errors":[{"code":11,"message":"You don\'t have permissions to view the specified user\'s inventory."}]}';

const COLLECTIBLES = '{"previousPageCursor":null,"nextPageCursor":"13176071_1_376f315f3a034be6cd8887eb6ae96607","data":[{"userAssetId":314736,"serialNumber":null,"assetId":1193534,"name":"Halloween Lorebook One","recentAveragePrice":11080,"originalPrice":15,"assetStock":1179,"buildersClubMembershipType":"None","isOnHold":false}]}';

describe('ids', () => {
    test('accepts plain positive integers only', () => {
        expect(idString(314736)).toBe('314736');
        expect(idString('314736')).toBe('314736');
        expect(idString(0)).toBeNull();
        expect(idString(-5)).toBeNull();
        expect(idString(1.5)).toBeNull();
        expect(idString('0x1f')).toBeNull();
        expect(idString('012')).toBeNull();
        expect(idString(2 ** 60)).toBeNull();
        expect(idString(null)).toBeNull();
    });
});

describe('direct item endpoint', () => {
    test('finds the exact copy', () => {
        const page = parseItemsPage({ status: 200, body: SELLER_HAS });
        expect(page).toEqual({ kind: 'ok', uaids: ['314736'], next: null });
        expect(itemVerdict([page], '314736', false)).toBe(ITEM_HAS);
    });
    test('another copy of the same item is not the copy', () => {
        const page = parseItemsPage({ status: 200, body: SELLER_HAS });
        expect(itemVerdict([page], '999999', false)).toBe(ITEM_NONE);
    });
    test('an empty inventory for that item means NONE', () => {
        expect(itemVerdict([parseItemsPage({ status: 200, body: EMPTY })], '314736', false)).toBe(ITEM_NONE);
    });
    test('private, errors and garbage prove nothing', () => {
        for (const p of [
            { status: 403, body: PRIVATE },
            { status: 429, body: '{"errors":[{"code":0,"message":"Too many requests"}]}' },
            { status: 500, body: '' },
            { status: 0, body: '' },
            { status: 200, body: 'not json' },
            { status: 200, body: '{"data":"nope"}' },
            { status: 200, body: '[]' },
            { status: 200, body: '{"nextPageCursor":null,"data":[{"instanceId":"abc"}]}' },
            { status: 200, body: '{"nextPageCursor":"bad cursor with spaces","data":[]}' },
        ]) {
            expect(itemVerdict([parseItemsPage(p)], '314736', false)).toBe(ITEM_UNKNOWN);
        }
    });
    test('unread pages make a miss UNKNOWN, never NONE', () => {
        const page = parseItemsPage({ status: 200, body: EMPTY });
        expect(itemVerdict([page], '314736', true)).toBe(ITEM_UNKNOWN);
    });
});

describe('collectibles hold', () => {
    test('reads the hold of the exact copy', () => {
        const page = parseCollectiblesPage({ status: 200, body: COLLECTIBLES });
        expect(page.kind).toBe('ok');
        expect(holdVerdict([page], '314736')).toBe(FILLER_BACK_UNHELD);
        const held = parseCollectiblesPage({ status: 200, body: COLLECTIBLES.replace('"isOnHold":false', '"isOnHold":true') });
        expect(holdVerdict([held], '314736')).toBe(FILLER_BACK_HELD);
    });
    test('a missing or odd hold field is UNKNOWN, never unheld', () => {
        const missing = parseCollectiblesPage({ status: 200, body: COLLECTIBLES.replace(',"isOnHold":false', '') });
        expect(holdVerdict([missing], '314736')).toBe(FILLER_UNKNOWN);
        const odd = parseCollectiblesPage({ status: 200, body: COLLECTIBLES.replace('"isOnHold":false', '"isOnHold":"false"') });
        expect(holdVerdict([odd], '314736')).toBe(FILLER_UNKNOWN);
    });
    test('not found, private or broken is UNKNOWN', () => {
        expect(holdVerdict([parseCollectiblesPage({ status: 200, body: COLLECTIBLES })], '1')).toBe(FILLER_UNKNOWN);
        expect(holdVerdict([parseCollectiblesPage({ status: 403, body: PRIVATE })], '314736')).toBe(FILLER_UNKNOWN);
        expect(holdVerdict([parseCollectiblesPage({ status: 200, body: '{}' })], '314736')).toBe(FILLER_UNKNOWN);
    });
});
