export const ITEM_UNKNOWN = 0;

export const ITEM_HAS = 1;

export const ITEM_NONE = 2;

export const FILLER_UNKNOWN = 0;

export const FILLER_ABSENT = 1;

export const FILLER_BACK_HELD = 2;

export const FILLER_BACK_UNHELD = 3;

export type Page = {
    status: number;
    body: string;
};

export type ItemsPage = {
    kind: 'unreadable';
} | {
    kind: 'ok';
    uaids: string[];
    next: string | null;
};

export type CollectiblesPage = {
    kind: 'unreadable';
} | {
    kind: 'ok';
    items: {
        uaid: string;
        onHold: boolean | null;
    }[];
    next: string | null;
};

const INTEGER = /^[1-9][0-9]{0,19}$/;

export function idString(value: unknown): string | null {
    if (typeof value === 'number') {
        if (!Number.isSafeInteger(value) || value <= 0)
            return null;
        return String(value);
    }
    if (typeof value === 'string' && INTEGER.test(value))
        return value;
    return null;
}

function parseJson(body: string): unknown {
    try {
        return JSON.parse(body);
    }
    catch {
        return null;
    }
}

function cursorOf(obj: Record<string, unknown>): string | null | undefined {
    const c = obj.nextPageCursor;
    if (c === null || c === undefined || c === '')
        return null;
    if (typeof c === 'string' && /^[A-Za-z0-9_\-=.]{1,200}$/.test(c))
        return c;
    return undefined;
}

export function parseItemsPage(page: Page): ItemsPage {
    if (page.status !== 200)
        return { kind: 'unreadable' };
    const json = parseJson(page.body);
    if (!json || typeof json !== 'object' || Array.isArray(json))
        return { kind: 'unreadable' };
    const obj = json as Record<string, unknown>;
    if (!Array.isArray(obj.data))
        return { kind: 'unreadable' };
    const next = cursorOf(obj);
    if (next === undefined)
        return { kind: 'unreadable' };
    const uaids: string[] = [];
    for (const row of obj.data) {
        if (!row || typeof row !== 'object')
            return { kind: 'unreadable' };
        const id = idString((row as Record<string, unknown>).instanceId);
        if (id === null)
            return { kind: 'unreadable' };
        uaids.push(id);
    }
    return { kind: 'ok', uaids, next };
}

export function parseCollectiblesPage(page: Page): CollectiblesPage {
    if (page.status !== 200)
        return { kind: 'unreadable' };
    const json = parseJson(page.body);
    if (!json || typeof json !== 'object' || Array.isArray(json))
        return { kind: 'unreadable' };
    const obj = json as Record<string, unknown>;
    if (!Array.isArray(obj.data))
        return { kind: 'unreadable' };
    const next = cursorOf(obj);
    if (next === undefined)
        return { kind: 'unreadable' };
    const items: {
        uaid: string;
        onHold: boolean | null;
    }[] = [];
    for (const row of obj.data) {
        if (!row || typeof row !== 'object')
            return { kind: 'unreadable' };
        const r = row as Record<string, unknown>;
        const id = idString(r.userAssetId);
        if (id === null)
            return { kind: 'unreadable' };
        items.push({ uaid: id, onHold: typeof r.isOnHold === 'boolean' ? r.isOnHold : null });
    }
    return { kind: 'ok', items, next };
}

export function itemVerdict(pages: ItemsPage[], uaid: string, morePagesLeft: boolean): number {
    for (const p of pages)
        if (p.kind !== 'ok')
            return ITEM_UNKNOWN;
    for (const p of pages)
        if (p.kind === 'ok' && p.uaids.includes(uaid))
            return ITEM_HAS;
    return morePagesLeft ? ITEM_UNKNOWN : ITEM_NONE;
}

export function holdVerdict(pages: CollectiblesPage[], uaid: string): number {
    for (const p of pages) {
        if (p.kind !== 'ok')
            return FILLER_UNKNOWN;
        const hit = p.items.find((i) => i.uaid === uaid);
        if (hit) {
            if (hit.onHold === true)
                return FILLER_BACK_HELD;
            if (hit.onHold === false)
                return FILLER_BACK_UNHELD;
            return FILLER_UNKNOWN;
        }
    }
    return FILLER_UNKNOWN;
}
