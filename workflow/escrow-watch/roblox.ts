export const ITEM_UNKNOWN = 0;

export const ITEM_HAS = 1;

export const ITEM_NONE = 2;

export const ITEM_HIDDEN = 3;

export const FILLER_UNKNOWN = 0;

export const FILLER_ABSENT = 1;

export const FILLER_BACK_HELD = 2;

export const FILLER_BACK_UNHELD = 3;

export type Page = {
    status: number;
    body: string;
};

export type LookupError = 'error';

export const ERROR: LookupError = 'error';

export type ItemsPage = {
    kind: 'error';
} | {
    kind: 'hidden';
} | {
    kind: 'ok';
    uaids: string[];
    next: string | null;
};

export type CollectiblesPage = {
    kind: 'error';
} | {
    kind: 'hidden';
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

export function isHiddenAnswer(page: Page): boolean {
    if (page.status !== 403 && page.status !== 400)
        return false;
    const json = parseJson(page.body);
    if (!json || typeof json !== 'object' || Array.isArray(json))
        return false;
    const errors = (json as Record<string, unknown>).errors;
    if (!Array.isArray(errors) || errors.length !== 1 || !errors[0] || typeof errors[0] !== 'object')
        return false;
    const e = errors[0] as Record<string, unknown>;
    if (page.status === 403)
        return e.code === 11;
    return e.code === 1 && e.field === 'userId';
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
        return isHiddenAnswer(page) ? { kind: 'hidden' } : { kind: 'error' };
    const json = parseJson(page.body);
    if (!json || typeof json !== 'object' || Array.isArray(json))
        return { kind: 'error' };
    const obj = json as Record<string, unknown>;
    if (!Array.isArray(obj.data))
        return { kind: 'error' };
    const next = cursorOf(obj);
    if (next === undefined)
        return { kind: 'error' };
    const uaids: string[] = [];
    for (const row of obj.data) {
        if (!row || typeof row !== 'object')
            return { kind: 'error' };
        const id = idString((row as Record<string, unknown>).instanceId);
        if (id === null)
            return { kind: 'error' };
        uaids.push(id);
    }
    return { kind: 'ok', uaids, next };
}

export function parseCollectiblesPage(page: Page): CollectiblesPage {
    if (page.status !== 200)
        return isHiddenAnswer(page) ? { kind: 'hidden' } : { kind: 'error' };
    const json = parseJson(page.body);
    if (!json || typeof json !== 'object' || Array.isArray(json))
        return { kind: 'error' };
    const obj = json as Record<string, unknown>;
    if (!Array.isArray(obj.data))
        return { kind: 'error' };
    const next = cursorOf(obj);
    if (next === undefined)
        return { kind: 'error' };
    const items: {
        uaid: string;
        onHold: boolean | null;
    }[] = [];
    for (const row of obj.data) {
        if (!row || typeof row !== 'object')
            return { kind: 'error' };
        const r = row as Record<string, unknown>;
        const id = idString(r.userAssetId);
        if (id === null)
            return { kind: 'error' };
        items.push({ uaid: id, onHold: typeof r.isOnHold === 'boolean' ? r.isOnHold : null });
    }
    return { kind: 'ok', items, next };
}

export function itemVerdict(pages: ItemsPage[], uaid: string, morePagesLeft: boolean): number | LookupError {
    if (pages.some((p) => p.kind === 'error'))
        return ERROR;
    if (pages.some((p) => p.kind === 'hidden'))
        return ITEM_HIDDEN;
    for (const p of pages)
        if (p.kind === 'ok' && p.uaids.includes(uaid))
            return ITEM_HAS;
    return morePagesLeft ? ITEM_UNKNOWN : ITEM_NONE;
}

export function holdVerdict(pages: CollectiblesPage[], uaid: string): number | LookupError {
    for (const p of pages) {
        if (p.kind === 'error')
            return ERROR;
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
