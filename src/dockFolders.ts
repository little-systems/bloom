// Dock folders: groups of pinned apps that live in the pinned row and open
// upward into a small app grid. Pinned apps themselves stay in pinned_apps.json;
// the folder membership and top-level order live in one settings key so older
// Bloom versions still see every pinned app (just ungrouped).

export const DOCK_FOLDERS_SETTING = "bloom-dock-folders";
export const DOCK_FOLDERS_VERSION = 1;
export const MAX_FOLDER_COLUMNS = 5;
export const MAX_FOLDER_ROWS = 5;
export const MAX_FOLDER_ITEMS = MAX_FOLDER_COLUMNS * MAX_FOLDER_ROWS;

/**
 * The folder grid expands in this order, adding width first and then height:
 * 1×1, 1×2, 2×2, 2×3, 3×3, 3×4, 4×4, 4×5, 5×5. Larger folders stay at
 * five columns and scroll vertically.
 */
export function folderGridShape(count: number): { columns: number; rows: number } {
	const n = Math.max(0, Math.floor(count));
	if (n <= 1) return { columns: 1, rows: 1 };
	let k = 1;
	while (k * (k + 1) < n) k++;
	const square = n <= k * k;
	return {
		columns: Math.min(square ? k : k + 1, MAX_FOLDER_COLUMNS),
		rows: Math.min(k, MAX_FOLDER_ROWS)
	};
}

export interface DockFolder {
	id: string;
	name: string;
	/** itemKey()s of the pinned apps in this folder, in display order. */
	items: string[];
	createdAt: number;
}

export type DockTopItem = { kind: "app"; key: string } | { kind: "folder"; id: string };

export interface DockLayout {
	version: number;
	folders: DockFolder[];
	top: DockTopItem[];
}

export function emptyDockLayout(): DockLayout {
	return { version: DOCK_FOLDERS_VERSION, folders: [], top: [] };
}

/** Whether every key would fit in the folder (keys already inside don't count). */
export function canAddAppsToFolder(
	folder: DockFolder | undefined,
	keys: Iterable<string>
): boolean {
	if (!folder) return false;
	const incoming = [...new Set(keys)].filter((key) => !folder.items.includes(key));
	return folder.items.length + incoming.length <= MAX_FOLDER_ITEMS;
}

const cleanKey = (value: unknown) => (typeof value === "string" ? value.trim() : "");

/** Parses a stored layout. Malformed entries are dropped, never thrown. */
export function parseDockLayout(raw: unknown): DockLayout {
	let value: unknown = raw;
	if (typeof raw === "string") {
		if (!raw.trim()) return emptyDockLayout();
		try {
			value = JSON.parse(raw);
		} catch {
			return emptyDockLayout();
		}
	}
	if (!value || typeof value !== "object") return emptyDockLayout();
	const record = value as Record<string, unknown>;
	const folders: DockFolder[] = [];
	const seenFolders = new Set<string>();
	if (Array.isArray(record.folders)) {
		for (const entry of record.folders) {
			if (!entry || typeof entry !== "object") continue;
			const folder = entry as Record<string, unknown>;
			const id = cleanKey(folder.id);
			if (!id || seenFolders.has(id)) continue;
			seenFolders.add(id);
			const items: string[] = [];
			const seenItems = new Set<string>();
			if (Array.isArray(folder.items)) {
				for (const item of folder.items) {
					const key = cleanKey(item);
					if (!key || seenItems.has(key)) continue;
					seenItems.add(key);
					items.push(key);
				}
			}
			const createdAt =
				typeof folder.createdAt === "number" && Number.isFinite(folder.createdAt)
					? folder.createdAt
					: 0;
			folders.push({
				id,
				name: typeof folder.name === "string" ? folder.name.trim() : "",
				items,
				createdAt
			});
		}
	}
	const top: DockTopItem[] = [];
	if (Array.isArray(record.top)) {
		for (const entry of record.top) {
			if (!entry || typeof entry !== "object") continue;
			const token = entry as Record<string, unknown>;
			if (token.kind === "app") {
				const key = cleanKey(token.key);
				if (key) top.push({ kind: "app", key });
			} else if (token.kind === "folder") {
				const id = cleanKey(token.id);
				if (id && seenFolders.has(id)) top.push({ kind: "folder", id });
			}
		}
	}
	return { version: DOCK_FOLDERS_VERSION, folders, top };
}

export function serializeDockLayout(layout: DockLayout): string {
	return JSON.stringify({
		version: DOCK_FOLDERS_VERSION,
		folders: layout.folders,
		top: layout.top
	});
}

export function topTokenId(token: DockTopItem): string {
	return token.kind === "app" ? `app:${token.key}` : `folder:${token.id}`;
}

/**
 * Makes a layout consistent with the current flat pin list:
 * - folder members must be pinned, appear in only one folder, and not also at
 *   the top level;
 * - every folder stays in the top-level order (even when empty);
 * - every pinned app is represented once, either in a folder or at the top
 *   level, with unrepresented pins appended in their existing order.
 */
export function reconcileDockLayout(layout: DockLayout | null, pinKeys: string[]): DockLayout {
	const orderedPins = [...new Set(pinKeys.map(cleanKey).filter(Boolean))];
	const pinSet = new Set(orderedPins);
	const assigned = new Set<string>();
	const folders: DockFolder[] = [];
	const seenFolderIds = new Set<string>();

	for (const folder of layout?.folders ?? []) {
		const id = cleanKey(folder.id);
		if (!id || seenFolderIds.has(id)) continue;
		seenFolderIds.add(id);
		const items: string[] = [];
		for (const item of folder.items ?? []) {
			if (items.length >= MAX_FOLDER_ITEMS) break;
			const key = cleanKey(item);
			if (!pinSet.has(key) || assigned.has(key)) continue;
			assigned.add(key);
			items.push(key);
		}
		folders.push({
			id,
			name: (folder.name ?? "").trim(),
			items,
			createdAt: typeof folder.createdAt === "number" ? folder.createdAt : 0
		});
	}
	const folderById = new Map(folders.map((folder) => [folder.id, folder]));

	const top: DockTopItem[] = [];
	const seenApps = new Set<string>();
	const seenFolders = new Set<string>();
	for (const token of layout?.top ?? []) {
		if (token.kind === "app") {
			const key = cleanKey(token.key);
			if (!pinSet.has(key) || assigned.has(key) || seenApps.has(key)) continue;
			seenApps.add(key);
			top.push({ kind: "app", key });
		} else {
			const id = cleanKey(token.id);
			if (!folderById.has(id) || seenFolders.has(id)) continue;
			seenFolders.add(id);
			top.push({ kind: "folder", id });
		}
	}
	for (const folder of folders) {
		if (seenFolders.has(folder.id)) continue;
		seenFolders.add(folder.id);
		top.push({ kind: "folder", id: folder.id });
	}
	const inFolder = new Set(folders.flatMap((folder) => folder.items));
	for (const key of orderedPins) {
		if (seenApps.has(key) || inFolder.has(key)) continue;
		seenApps.add(key);
		top.push({ kind: "app", key });
	}
	return { version: DOCK_FOLDERS_VERSION, folders, top };
}

/** Pin keys ordered by the layout: top-level tokens in order, each folder's
 * members in folder order; any pins not yet in the layout follow. */
export function orderedPinKeys(layout: DockLayout, pinKeys: string[]): string[] {
	const folderById = new Map(layout.folders.map((folder) => [folder.id, folder]));
	const out: string[] = [];
	const seen = new Set<string>();
	const add = (key: string) => {
		if (seen.has(key)) return;
		seen.add(key);
		out.push(key);
	};
	for (const token of layout.top) {
		if (token.kind === "app") add(token.key);
		else folderById.get(token.id)?.items.forEach(add);
	}
	for (const key of pinKeys) add(key);
	return out;
}

export function newFolderId(existing: Iterable<string> = []): string {
	const taken = new Set(existing);
	let id = "";
	do {
		id = `f${Date.now().toString(36)}${Math.random().toString(36).slice(2, 7)}`;
	} while (taken.has(id));
	return id;
}

function detachKeys(layout: DockLayout, keys: Iterable<string>): DockLayout {
	const remove = new Set(keys);
	return {
		...layout,
		folders: layout.folders.map((folder) => ({
			...folder,
			items: folder.items.filter((key) => !remove.has(key))
		})),
		top: layout.top.filter((token) => !(token.kind === "app" && remove.has(token.key)))
	};
}

/** Creates a folder, optionally moving existing pins into it. */
export function createFolder(
	layout: DockLayout,
	folder: { id: string; name: string; items?: string[]; createdAt?: number },
	atTopIndex?: number
): DockLayout {
	const items = [...new Set(folder.items ?? [])].slice(0, MAX_FOLDER_ITEMS);
	const next = detachKeys(layout, items);
	const token: DockTopItem = { kind: "folder", id: folder.id };
	const index =
		atTopIndex === undefined ? next.top.length : Math.max(0, Math.min(atTopIndex, next.top.length));
	const created: DockFolder = {
		id: folder.id,
		name: folder.name,
		items,
		createdAt: folder.createdAt ?? Date.now()
	};
	return {
		...next,
		folders: [...next.folders.filter((existing) => existing.id !== folder.id), created],
		top: [...next.top.slice(0, index), token, ...next.top.slice(index)]
	};
}

/** Moves a pinned app into a folder, detaching it from the top level or another folder. */
export function moveAppToFolder(layout: DockLayout, appKey: string, folderId: string): DockLayout {
	const folder = layout.folders.find((entry) => entry.id === folderId);
	if (!folder) return layout;
	if (folder.items.includes(appKey) || !canAddAppsToFolder(folder, [appKey])) return layout;
	const next = detachKeys(layout, [appKey]);
	return {
		...next,
		folders: next.folders.map((entry) =>
			entry.id === folderId ? { ...entry, items: [...entry.items, appKey] } : entry
		)
	};
}

export function addAppsToFolder(
	layout: DockLayout,
	folderId: string,
	appKeys: string[]
): DockLayout {
	return appKeys.reduce((next, key) => moveAppToFolder(next, key, folderId), layout);
}

/** Takes an app out of a folder and returns it to the top level. By default it
 * lands right after the folder so it stays easy to find. */
export function removeAppFromFolder(
	layout: DockLayout,
	folderId: string,
	appKey: string,
	atTopIndex?: number
): DockLayout {
	const folder = layout.folders.find((entry) => entry.id === folderId);
	if (!folder || !folder.items.includes(appKey)) return layout;
	const next = {
		...layout,
		folders: layout.folders.map((entry) =>
			entry.id === folderId
				? { ...entry, items: entry.items.filter((key) => key !== appKey) }
				: entry
		),
		top: layout.top.filter((token) => !(token.kind === "app" && token.key === appKey))
	};
	const folderTopIndex = next.top.findIndex(
		(token) => token.kind === "folder" && token.id === folderId
	);
	const index =
		atTopIndex === undefined
			? folderTopIndex === -1
				? next.top.length
				: folderTopIndex + 1
			: Math.max(0, Math.min(atTopIndex, next.top.length));
	return {
		...next,
		top: [...next.top.slice(0, index), { kind: "app", key: appKey }, ...next.top.slice(index)]
	};
}

/** Wraps one app in a new folder at the app's old spot (or after its current folder). */
export function moveAppToNewFolder(
	layout: DockLayout,
	appKey: string,
	folder: { id: string; name: string; createdAt?: number },
	fromFolderId?: string
): DockLayout {
	let index = layout.top.length;
	const topIndex = layout.top.findIndex((token) => token.kind === "app" && token.key === appKey);
	if (topIndex !== -1) index = topIndex;
	else if (fromFolderId) {
		const folderIndex = layout.top.findIndex(
			(token) => token.kind === "folder" && token.id === fromFolderId
		);
		if (folderIndex !== -1) index = folderIndex + 1;
	}
	const next = detachKeys(layout, [appKey]);
	const token: DockTopItem = { kind: "folder", id: folder.id };
	const clamped = Math.max(0, Math.min(index, next.top.length));
	const created: DockFolder = {
		id: folder.id,
		name: folder.name,
		items: [appKey],
		createdAt: folder.createdAt ?? Date.now()
	};
	return {
		...next,
		folders: [...next.folders, created],
		top: [...next.top.slice(0, clamped), token, ...next.top.slice(clamped)]
	};
}

/** Combines two pinned apps into one new folder at the earlier app's spot. */
export function mergeAppsIntoNewFolder(
	layout: DockLayout,
	appKeyA: string,
	appKeyB: string,
	folder: { id: string; name: string; createdAt?: number }
): DockLayout {
	const items = [...new Set([appKeyB, appKeyA])];
	const topIndices = items
		.map((key) => layout.top.findIndex((token) => token.kind === "app" && token.key === key))
		.filter((index) => index >= 0);
	const atTopIndex = topIndices.length > 0 ? Math.min(...topIndices) : undefined;
	return createFolder(
		layout,
		{ id: folder.id, name: folder.name, items, createdAt: folder.createdAt },
		atTopIndex
	);
}

export function renameFolder(layout: DockLayout, folderId: string, name: string): DockLayout {
	const trimmed = name.trim();
	if (!trimmed) return layout;
	return {
		...layout,
		folders: layout.folders.map((folder) =>
			folder.id === folderId ? { ...folder, name: trimmed } : folder
		)
	};
}

/** Dissolves a folder; its member apps return to the top level where it was. */
export function ungroupFolder(layout: DockLayout, folderId: string): DockLayout {
	const folder = layout.folders.find((entry) => entry.id === folderId);
	if (!folder) return layout;
	const apps: DockTopItem[] = folder.items.map((key) => ({ kind: "app", key }));
	const top: DockTopItem[] = [];
	let placed = false;
	for (const token of layout.top) {
		if (token.kind === "folder" && token.id === folderId) {
			top.push(...apps);
			placed = true;
		} else {
			top.push(token);
		}
	}
	if (!placed) top.push(...apps);
	return {
		...layout,
		folders: layout.folders.filter((entry) => entry.id !== folderId),
		top
	};
}

/** Rewrites every app key in the layout through `keyMap` (old pin key → new pin key). */
export function remapLayoutKeys(layout: DockLayout, keyMap: Map<string, string>): DockLayout {
	const map = (key: string) => keyMap.get(key) ?? key;
	return {
		...layout,
		folders: layout.folders.map((folder) => ({
			...folder,
			items: folder.items.map(map)
		})),
		top: layout.top.map((token) =>
			token.kind === "app" ? { ...token, key: map(token.key) } : token
		)
	};
}

export function reorderTopTokens(layout: DockLayout, orderedIds: string[]): DockLayout {
	const byId = new Map(layout.top.map((token) => [topTokenId(token), token]));
	const ordered: DockTopItem[] = [];
	const seen = new Set<string>();
	for (const id of orderedIds) {
		const token = byId.get(id);
		if (!token || seen.has(id)) continue;
		seen.add(id);
		ordered.push(token);
	}
	for (const token of layout.top) {
		const id = topTokenId(token);
		if (seen.has(id)) continue;
		seen.add(id);
		ordered.push(token);
	}
	return { ...layout, top: ordered };
}

export function reorderFolderItems(
	layout: DockLayout,
	folderId: string,
	orderedKeys: string[]
): DockLayout {
	const folder = layout.folders.find((entry) => entry.id === folderId);
	if (!folder) return layout;
	const present = new Set(folder.items);
	const ordered: string[] = [];
	const seen = new Set<string>();
	for (const key of orderedKeys) {
		if (!present.has(key) || seen.has(key)) continue;
		seen.add(key);
		ordered.push(key);
	}
	for (const key of folder.items) {
		if (seen.has(key)) continue;
		seen.add(key);
		ordered.push(key);
	}
	return {
		...layout,
		folders: layout.folders.map((entry) =>
			entry.id === folderId ? { ...entry, items: ordered } : entry
		)
	};
}
