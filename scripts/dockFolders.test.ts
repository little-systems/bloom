import { expect, test } from "bun:test";
import {
	addAppsToFolder,
	canAddAppsToFolder,
	createFolder,
	emptyDockLayout,
	folderGridShape,
	MAX_FOLDER_ITEMS,
	mergeAppsIntoNewFolder,
	moveAppToFolder,
	moveAppToNewFolder,
	orderedPinKeys,
	parseDockLayout,
	reconcileDockLayout,
	remapLayoutKeys,
	removeAppFromFolder,
	renameFolder,
	reorderFolderItems,
	reorderTopTokens,
	serializeDockLayout,
	topTokenId,
	ungroupFolder
} from "../src/dockFolders";

const keys = ["a", "b", "c", "d"];

test("folder capacity is hard-capped at 25 apps", () => {
	const keys25 = Array.from({ length: 26 }, (_, i) => `app${i}`);
	const full = reconcileDockLayout(
		{
			version: 1,
			folders: [{ id: "f1", name: "Full", items: keys25, createdAt: 1 }],
			top: [{ kind: "folder", id: "f1" }]
		},
		keys25
	);
	expect(full.folders[0].items).toHaveLength(MAX_FOLDER_ITEMS);
	expect(full.folders[0].items).not.toContain("app25");
	expect(full.top).toContainEqual({ kind: "app", key: "app25" });

	const almost = reconcileDockLayout(
		{
			version: 1,
			folders: [{ id: "f1", name: "Full", items: keys25.slice(0, 24), createdAt: 1 }],
			top: [
				{ kind: "folder", id: "f1" },
				{ kind: "app", key: "app24" },
				{ kind: "app", key: "app25" }
			]
		},
		keys25
	);
	expect(canAddAppsToFolder(almost.folders[0], ["app24"])).toBe(true);
	expect(canAddAppsToFolder(almost.folders[0], ["app24", "app25"])).toBe(false);
	const with24 = moveAppToFolder(almost, "app24", "f1");
	expect(with24.folders[0].items).toHaveLength(25);
	const rejected = moveAppToFolder(with24, "app25", "f1");
	expect(rejected.folders[0].items).toHaveLength(25);
	expect(rejected.top).toContainEqual({ kind: "app", key: "app25" });
	// re-adding an existing member is a no-op
	expect(moveAppToFolder(with24, "app0", "f1")).toEqual(with24);
	// createFolder never creates an oversized folder
	const created = createFolder(reconcileDockLayout(null, keys25), {
		id: "f2",
		name: "Big",
		items: keys25
	});
	expect(created.folders[0].items).toHaveLength(25);
});

test("folder grid grows horizontally then vertically up to 5×5", () => {
	expect(folderGridShape(0)).toEqual({ columns: 1, rows: 1 });
	expect(folderGridShape(1)).toEqual({ columns: 1, rows: 1 });
	expect(folderGridShape(2)).toEqual({ columns: 2, rows: 1 });
	expect(folderGridShape(3)).toEqual({ columns: 2, rows: 2 });
	expect(folderGridShape(4)).toEqual({ columns: 2, rows: 2 });
	expect(folderGridShape(5)).toEqual({ columns: 3, rows: 2 });
	expect(folderGridShape(6)).toEqual({ columns: 3, rows: 2 });
	expect(folderGridShape(9)).toEqual({ columns: 3, rows: 3 });
	expect(folderGridShape(10)).toEqual({ columns: 4, rows: 3 });
	expect(folderGridShape(12)).toEqual({ columns: 4, rows: 3 });
	expect(folderGridShape(13)).toEqual({ columns: 4, rows: 4 });
	expect(folderGridShape(16)).toEqual({ columns: 4, rows: 4 });
	expect(folderGridShape(17)).toEqual({ columns: 5, rows: 4 });
	expect(folderGridShape(20)).toEqual({ columns: 5, rows: 4 });
	expect(folderGridShape(21)).toEqual({ columns: 5, rows: 5 });
	expect(folderGridShape(25)).toEqual({ columns: 5, rows: 5 });
	expect(folderGridShape(26)).toEqual({ columns: 5, rows: 5 });
});

test("parse drops malformed entries and keeps valid ones", () => {
	const parsed = parseDockLayout(
		JSON.stringify({
			folders: [
				{ id: "f1", name: " Media ", items: ["a", "a", 3, ""] },
				{ id: "f1", name: "Duplicate", items: ["b"] },
				{ id: "", name: "No id", items: [] }
			],
			top: [
				{ kind: "app", key: "a" },
				{ kind: "folder", id: "f1" },
				{ kind: "folder", id: "missing" },
				{ kind: "wat" }
			]
		})
	);
	expect(parsed).toEqual({
		version: 1,
		folders: [{ id: "f1", name: "Media", items: ["a"], createdAt: 0 }],
		top: [
			{ kind: "app", key: "a" },
			{ kind: "folder", id: "f1" }
		]
	});
	expect(parseDockLayout("not json")).toEqual(emptyDockLayout());
});

test("reconcile removes stale members, duplicates and top copies", () => {
	const layout = {
		version: 1,
		folders: [
			{ id: "f1", name: "One", items: ["a", "missing", "a"], createdAt: 1 },
			{ id: "f2", name: "Two", items: ["a", "b", "c"], createdAt: 2 }
		],
		top: [
			{ kind: "app" as const, key: "b" },
			{ kind: "app" as const, key: "gone" },
			{ kind: "folder" as const, id: "f1" }
		]
	};
	const reconciled = reconcileDockLayout(layout, keys);
	expect(reconciled.folders).toEqual([
		{ id: "f1", name: "One", items: ["a"], createdAt: 1 },
		{ id: "f2", name: "Two", items: ["b", "c"], createdAt: 2 }
	]);
	expect(reconciled.top).toEqual([
		{ kind: "folder", id: "f1" },
		{ kind: "folder", id: "f2" },
		{ kind: "app", key: "d" }
	]);
});

test("orderedPinKeys follows top-level tokens and folder item order", () => {
	const layout = reconcileDockLayout(
		{
			version: 1,
			folders: [{ id: "f1", name: "Media", items: ["c", "b"], createdAt: 1 }],
			top: [
				{ kind: "app", key: "a" },
				{ kind: "folder", id: "f1" },
				{ kind: "app", key: "d" }
			]
		},
		keys
	);
	expect(orderedPinKeys(layout, keys)).toEqual(["a", "c", "b", "d"]);
});

test("createFolder detaches moved apps from top level and other folders", () => {
	const start = reconcileDockLayout(null, keys);
	const withFolder = createFolder(start, { id: "f1", name: "Media", items: ["b"] }, 1);
	expect(withFolder.top).toEqual([
		{ kind: "app", key: "a" },
		{ kind: "folder", id: "f1" },
		{ kind: "app", key: "c" },
		{ kind: "app", key: "d" }
	]);
	const movedAgain = createFolder(withFolder, { id: "f2", name: "Other", items: ["b"] });
	expect(movedAgain.folders.find((folder) => folder.id === "f1")?.items).toEqual([]);
	expect(movedAgain.folders.find((folder) => folder.id === "f2")?.items).toEqual(["b"]);
});

test("moving apps in and out keeps the top-level order intact", () => {
	const start = createFolder(
		reconcileDockLayout(null, keys),
		{ id: "f1", name: "Media", items: [] },
		1
	);
	const one = moveAppToFolder(start, "c", "f1");
	expect(orderedPinKeys(one, keys)).toEqual(["a", "c", "b", "d"]);
	const two = addAppsToFolder(one, "f1", ["b", "d"]);
	expect(two.folders[0].items).toEqual(["c", "b", "d"]);
	expect(two.top).toEqual([
		{ kind: "app", key: "a" },
		{ kind: "folder", id: "f1" }
	]);
	const removed = removeAppFromFolder(two, "f1", "b");
	expect(removed.folders[0].items).toEqual(["c", "d"]);
	expect(removed.top).toEqual([
		{ kind: "app", key: "a" },
		{ kind: "folder", id: "f1" },
		{ kind: "app", key: "b" }
	]);
	const placed = removeAppFromFolder(removed, "f1", "c", 0);
	expect(placed.top[0]).toEqual({ kind: "app", key: "c" });
});

test("moveAppToNewFolder wraps an app at its old top-level spot", () => {
	const start = reconcileDockLayout(null, keys);
	const next = moveAppToNewFolder(start, "b", { id: "f1", name: "New" });
	expect(next.top).toEqual([
		{ kind: "app", key: "a" },
		{ kind: "folder", id: "f1" },
		{ kind: "app", key: "c" },
		{ kind: "app", key: "d" }
	]);
	expect(next.folders[0].items).toEqual(["b"]);
});

test("merging two apps creates a folder at the earlier app's spot", () => {
	const start = reconcileDockLayout(null, keys);
	const next = mergeAppsIntoNewFolder(start, "a", "c", { id: "f1", name: "New" });
	expect(next.top).toEqual([
		{ kind: "folder", id: "f1" },
		{ kind: "app", key: "b" },
		{ kind: "app", key: "d" }
	]);
	expect(next.folders[0].items).toEqual(["c", "a"]);
	const same = mergeAppsIntoNewFolder(start, "b", "b", { id: "f2", name: "One" });
	expect(same.folders[0].items).toEqual(["b"]);
});

test("rename ignores blank names; ungroup restores apps in place", () => {
	const start = createFolder(
		reconcileDockLayout(null, keys),
		{ id: "f1", name: "Media", items: ["b", "c"] },
		0
	);
	expect(renameFolder(start, "f1", "  ").folders[0].name).toBe("Media");
	const renamed = renameFolder(start, "f1", "  Games ");
	expect(renamed.folders[0].name).toBe("Games");
	const ungrouped = ungroupFolder(renamed, "f1");
	expect(ungrouped.folders).toEqual([]);
	expect(ungrouped.top.map(topTokenId)).toEqual(["app:b", "app:c", "app:a", "app:d"]);
});

test("top-level and folder reorder clamp to known tokens", () => {
	const start = createFolder(reconcileDockLayout(null, keys), {
		id: "f1",
		name: "Media",
		items: ["c", "d"]
	});
	const ids = start.top.map(topTokenId);
	const reversed = reorderTopTokens(start, [...ids].reverse());
	expect(reversed.top.map(topTokenId)).toEqual([...ids].reverse());
	expect(reorderTopTokens(start, ["missing"]).top).toEqual(start.top);
	const folderReordered = reorderFolderItems(start, "f1", ["d", "c", "stale"]);
	expect(folderReordered.folders[0].items).toEqual(["d", "c"]);
});

test("remapLayoutKeys follows renamed pin identities", () => {
	const start = createFolder(reconcileDockLayout(null, keys), {
		id: "f1",
		name: "Media",
		items: ["b"]
	});
	const remapped = remapLayoutKeys(start, new Map([["b", "web-b"]]));
	expect(remapped.folders[0].items).toEqual(["web-b"]);
	const serialized = serializeDockLayout(remapped);
	expect(parseDockLayout(serialized)).toEqual(remapped);
});
