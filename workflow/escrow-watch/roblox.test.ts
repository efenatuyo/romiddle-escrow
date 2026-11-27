import { describe, expect, test } from 'bun:test';

import { ERROR, FILLER_BACK_HELD, FILLER_BACK_UNHELD, FILLER_UNKNOWN, ITEM_HAS, ITEM_HIDDEN, ITEM_NONE, ITEM_UNKNOWN, holdVerdict, idString, itemVerdict, parseCollectiblesPage, parseItemsPage, } from './roblox';

const SELLER_HAS = '{"previousPageCursor":null,"nextPageCursor":null,"data":[{"id":1193534,"name":"Halloween Lorebook One","type":"Asset","instanceId":314736}]}';

const EMPTY = '{"previousPageCursor":null,"nextPageCursor":null,"data":[]}';

const PRIVATE = '{"errors":[{"code":11,"message":"You don\'t have permissions to view the specified user\'s inventory."}]}';

const NO_USER = '{"errors":[{"code":1,"message":"The specified user does not exist!","field":"userId"}]}';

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
    test('private and deleted accounts are HIDDEN: Roblox answered, the user hides it', () => {
        expect(itemVerdict([parseItemsPage({ status: 403, body: PRIVATE })], '314736', false)).toBe(ITEM_HIDDEN);
        expect(itemVerdict([parseItemsPage({ status: 400, body: NO_USER })], '314736', false)).toBe(ITEM_HIDDEN);
    });
    test('errors and garbage are ERROR, never HIDDEN (audit 2026-11-27)', () => {
        for (const p of [
            { status: 403, body: '' },
            { status: 403, body: '{"errors":[{"code":0,"message":"Token Validation Failed"}]}' },
            { status: 400, body: '{"errors":[{"code":1,"message":"bad asset","field":"assetId"}]}' },
            { status: 429, body: '{"errors":[{"code":0,"message":"Too many requests"}]}' },
            { status: 500, body: '' },
            { status: 0, body: '' },
            { status: 200, body: 'not json' },
            { status: 200, body: '{"data":"nope"}' },
            { status: 200, body: '[]' },
            { status: 200, body: '{"nextPageCursor":null,"data":[{"instanceId":"abc"}]}' },
            { status: 200, body: '{"nextPageCursor":"bad cursor with spaces","data":[]}' },
        ]) {
            expect(itemVerdict([parseItemsPage(p)], '314736', false)).toBe(ERROR);
        }
    });
    test('one failed page spoils the whole lookup', () => {
        const ok = parseItemsPage({ status: 200, body: EMPTY });
        expect(itemVerdict([ok, parseItemsPage({ status: 500, body: '' })], '314736', false)).toBe(ERROR);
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
    test('not found or private is UNKNOWN; a broken answer is ERROR', () => {
        expect(holdVerdict([parseCollectiblesPage({ status: 200, body: COLLECTIBLES })], '1')).toBe(FILLER_UNKNOWN);
        expect(holdVerdict([parseCollectiblesPage({ status: 403, body: PRIVATE })], '314736')).toBe(FILLER_UNKNOWN);
        expect(holdVerdict([parseCollectiblesPage({ status: 200, body: '{}' })], '314736')).toBe(ERROR);
        expect(holdVerdict([parseCollectiblesPage({ status: 503, body: '' })], '314736')).toBe(ERROR);
    });
});
