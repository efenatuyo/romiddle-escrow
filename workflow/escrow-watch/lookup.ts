import { HTTPClient, text, type NodeRuntime } from '@chainlink/cre-sdk';

import { ERROR, FILLER_ABSENT, FILLER_UNKNOWN, ITEM_HAS, ITEM_HIDDEN, ITEM_NONE, ITEM_UNKNOWN, holdVerdict, itemVerdict, parseCollectiblesPage, parseItemsPage, type CollectiblesPage, type ItemsPage, } from './roblox';

import { STATE_ACTIVE, STATE_DELIVERED } from './report';

import { encodeResult } from './plan';

export type RobloxConfig = {
    robloxInventoryBase: string;
    maxItemPages: number;
    maxFillerPages: number;
};

class Skip extends Error {
}

class Budget {
    used = 0;
    constructor(private readonly allowance: number) { }
    take(): void {
        if (this.used >= this.allowance)
            throw new Skip('request allowance used up');
        this.used += 1;
    }
}

function getPage(node: NodeRuntime<RobloxConfig>, budget: Budget, url: string): {
    status: number;
    body: string;
} {
    budget.take();
    try {
        const response = new HTTPClient().sendRequest(node, { url, method: 'GET' }).result();
        return { status: response.statusCode, body: text(response) };
    }
    catch {
        return { status: 0, body: '' };
    }
}

function sure(v: number | typeof ERROR): number {
    if (v === ERROR)
        throw new Skip('no usable answer');
    return v;
}

function lookupItem(node: NodeRuntime<RobloxConfig>, budget: Budget, userId: string, assetId: string, uaid: string): number {
    const base = `${node.config.robloxInventoryBase}/v1/users/${userId}/items/Asset/${assetId}?limit=100`;
    const pages: ItemsPage[] = [];
    let cursor: string | null = null;
    for (let i = 0; i < node.config.maxItemPages; i++) {
        const page = parseItemsPage(getPage(node, budget, cursor ? `${base}&cursor=${encodeURIComponent(cursor)}` : base));
        pages.push(page);
        if (page.kind !== 'ok')
            break;
        if (page.uaids.includes(uaid))
            return ITEM_HAS;
        cursor = page.next;
        if (cursor === null)
            break;
    }
    return sure(itemVerdict(pages, uaid, cursor !== null));
}

function lookupFiller(node: NodeRuntime<RobloxConfig>, budget: Budget, buyerId: string, assetId: string, uaid: string, withHold: boolean): number {
    const at = lookupItem(node, budget, buyerId, assetId, uaid);
    if (at === ITEM_NONE)
        return FILLER_ABSENT;
    if (at !== ITEM_HAS || !withHold)
        return FILLER_UNKNOWN;
    const base = `${node.config.robloxInventoryBase}/v1/users/${buyerId}/assets/collectibles?limit=100`;
    const pages: CollectiblesPage[] = [];
    let cursor: string | null = null;
    for (let i = 0; i < node.config.maxFillerPages; i++) {
        const page = parseCollectiblesPage(getPage(node, budget, cursor ? `${base}&cursor=${encodeURIComponent(cursor)}` : base));
        pages.push(page);
        if (page.kind !== 'ok' || page.items.some((x) => x.uaid === uaid))
            break;
        cursor = page.next;
        if (cursor === null)
            break;
    }
    return sure(holdVerdict(pages, uaid));
}

export const observeOrder = (node: NodeRuntime<RobloxConfig>, state: string, sellerId: string, buyerId: string, itemAssetId: string, itemUaid: string, fillerAssetId: string, fillerUaid: string, allowance: string): string => {
    const budget = new Budget(Number(allowance));
    try {
        const active = state === String(STATE_ACTIVE);
        const seller = lookupItem(node, budget, sellerId, itemAssetId, itemUaid);
        const buyer = lookupItem(node, budget, buyerId, itemAssetId, itemUaid);
        let filler = FILLER_UNKNOWN;
        const readable = buyer !== ITEM_UNKNOWN && buyer !== ITEM_HIDDEN;
        if (active && buyer === ITEM_HAS)
            filler = lookupFiller(node, budget, buyerId, fillerAssetId, fillerUaid, false);
        else if (state === String(STATE_DELIVERED) && readable)
            filler = lookupFiller(node, budget, buyerId, fillerAssetId, fillerUaid, true);
        return encodeResult({ seller, buyer, filler }, budget.used);
    }
    catch (e) {
        if (e instanceof Skip)
            return encodeResult(null, budget.used);
        throw e;
    }
};
