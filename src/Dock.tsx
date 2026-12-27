import { t, tCount, useTranslation, resolveLanguage, setLocale } from "./i18n";
import {
	Fragment,
	useState,
	useEffect,
	useLayoutEffect,
	useMemo,
	useRef,
	useCallback,
	memo
} from "react";
import { motion, AnimatePresence } from "framer-motion";
import { invoke } from "@tauri-apps/api/core";
import { ChevronDown, ChevronUp, FolderPlus } from "lucide-react";
import { listen } from "./tauriEvent";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import "./Dock.css";
import { EdgeSurface } from "./components/EdgeSurface";
import { initTheme } from "./theme";
import { useSettingsSync } from "./hooks/useSettingsSync";
import { useWindowMonitorContext } from "./hooks/useWindowMonitorContext";
import { useOnboardingReveal } from "./hooks/useOnboardingReveal";
import {
	DOCK_MONITOR_MODES_KEY,
	DOCK_PER_MONITOR_APPS_KEY,
	parseMonitorModes,
	resolveBehaviorMode,
	type MonitorModeOverrides
} from "./monitors";
import { reloadIfMirrorWasStale } from "./hooks/settingsMirror";
import { dockOverlapSpan, menuInputRect, popupInputRect } from "./dockGeometry";

import {
	canMatchByProgram,
	isSameWebApp,
	isWebAppId,
	dockIconKey,
	matchesPackagedExecutable,
	matchesPinnedExecutable,
	mergeTrayApps,
	parseHiddenBackgroundPaths,
	pinnableApp,
	refreshDockPins,
	selectDockTrayApps,
	selectHiddenTrayApps,
	trayIconLabel,
	trayInteractionIds,
	type AppInfo,
	type TrayApp
} from "./dockApps";
import { driveLetter, hideDrive, removeCustomFolder, type DockExtra } from "./dockExtras";
import {
	DRAG_RAISE_DELAY_MS,
	droppedFiles,
	insertionIndex,
	isPinningDrag,
	type DockDragEvent,
	type DraggedItem
} from "./dockDrop";
import {
	DOCK_FOLDERS_SETTING,
	addAppsToFolder as addAppsToFolderLayout,
	createFolder as createFolderLayout,
	canAddAppsToFolder,
	emptyDockLayout,
	MAX_FOLDER_ITEMS,
	mergeAppsIntoNewFolder,
	moveAppToFolder as moveAppToFolderLayout,
	moveAppToNewFolder as moveAppToNewFolderLayout,
	newFolderId,
	orderedPinKeys,
	parseDockLayout,
	reconcileDockLayout,
	remapLayoutKeys,
	removeAppFromFolder as removeAppFromFolderLayout,
	renameFolder as renameFolderLayout,
	reorderFolderItems as reorderFolderItemsLayout,
	reorderTopTokens,
	serializeDockLayout,
	topTokenId,
	ungroupFolder,
	type DockFolder,
	type DockLayout
} from "./dockFolders";
import {
	DockFolderPanel,
	FolderIconArt,
	folderName,
	folderPanelWidth,
	type ResolvedIcon
} from "./components/DockFolderPanel";
import { createRegionSender, measureElements, padRect, type RegionRect } from "./windowRegion";

// Host processes (Edge/Chrome/Brave/ApplicationFrameHost) run every PWA/UWP
// window, so their window title must be part of their identity — otherwise two
// PWAs running under the same browser collapse into a single dock item.
const HOST_PROCESSES = ["msedge.exe", "chrome.exe", "brave.exe", "applicationframehost.exe"];
export function isBrowserHost(path: string) {
	const p = path.toLowerCase();
	return HOST_PROCESSES.some((host) => p.includes(host));
}

// Stable identity for a dock item.
export function appIdentity(p: string, executable?: string, name?: string) {
	if (!p) return "";
	const normalized = p.toLowerCase().replace(/\\/g, "/");
	// Shell application ids (AUMIDs) and bare names are unique on their own.
	if (!normalized.includes("/")) return normalized;
	if (name && isBrowserHost(normalized)) {
		return `${normalized}:${name.toLowerCase()}`;
	}
	if (executable) return `${normalized}:${executable.toLowerCase()}`;
	return normalized;
}

const itemKey = (app: AppInfo) => appIdentity(app.path, app.executable, app.name);
const folderIconKey = (folderId: string) => `dock-folder:${folderId}`;
/** How long an app dragged over another dock app must stay there before the
 * hover turns into a "create folder" target. */
const MERGE_HOVER_DELAY_MS = 380;

type TopEntry =
	| { kind: "app"; tokenId: string; key: string; app: AppInfo }
	| {
			kind: "folder";
			tokenId: string;
			folder: DockFolder;
			apps: { app: AppInfo; key: string }[];
			runningCount: number;
			runningBackground: boolean;
	  };

type DraggedTop =
	| { kind: "app"; appKey: string; tokenId: string }
	| { kind: "folder"; folderId: string; tokenId: string };

// WinEvent notifications can arrive for windows that do not change the dock.
// Keep the existing array when its visible content is identical so Framer
// Motion does not restart dock layout work on every notification.
function sameRunningApps(left: AppInfo[], right: AppInfo[]): boolean {
	return (
		left.length === right.length &&
		left.every((app, index) => {
			const next = right[index];
			return (
				app.name === next.name &&
				app.path === next.path &&
				app.icon === next.icon &&
				app.is_running === next.is_running &&
				app.is_background === next.is_background &&
				app.hwnd === next.hwnd &&
				app.executable === next.executable &&
				(app.tray_ids?.join("\0") ?? "") === (next.tray_ids?.join("\0") ?? "") &&
				JSON.stringify(app.all_hwnds ?? []) === JSON.stringify(next.all_hwnds ?? [])
			);
		})
	);
}

// Fuzzy identity: a running window and its installed/pinned entry often carry
// different paths (exe vs .lnk vs AUMID), so exact keys miss and the same app
// looks pinnable twice. Mirrors the dock list's own pinned↔running matching.
export function isSameApp(a: AppInfo, b: AppInfo): boolean {
	if (!a.path || !b.path) return false;
	if (itemKey(a) === itemKey(b)) return true;
	if (matchesPackagedExecutable(a, b)) return true;
	// A web app pinned by its id and its running window (its browser's process).
	if (isSameWebApp(a, b)) return true;
	// Browser hosts run many apps under one exe — only the full identity
	// (which folds in the window/AUMID name) can match those.
	if (isBrowserHost(a.path) || isBrowserHost(b.path)) return false;
	if (matchesPinnedExecutable(a, b)) return true;
	const aId = isIdentifier(a.path);
	const bId = isIdentifier(b.path);
	// Two opaque shell ids match only exactly (checked above).
	if (aId && bId) return false;
	if (aId !== bId) {
		// One side is a shell id (AUMID), the other a file path. AUMIDs embed
		// the product name (ZedIndustries.Zed, com.squirrel.Figma.Figma), so
		// match on overlapping display names plus id/stem cross-containment.
		// This is the common shape: installed entries come from the AppsFolder
		// scan (AUMID) while pinned entries are exe/.lnk paths.
		const fileSide = aId ? b : a;
		const idLower = (aId ? a : b).path.toLowerCase();
		const na = a.name.toLowerCase();
		const nb = b.name.toLowerCase();
		if (na !== nb && !na.includes(nb) && !nb.includes(na)) return false;
		const stem = (fileSide.executable?.toLowerCase() || fileOf(fileSide.path)).replace(
			/\.(exe|lnk)$/,
			""
		);
		return stem.length >= 3 && idLower.includes(stem);
	}
	if (appIdentity(a.path) === appIdentity(b.path)) return true;
	const normExe = (s: string) => (s.endsWith(".exe") ? s : `${s}.exe`);
	const aExe = a.executable?.toLowerCase() || fileOf(a.path);
	const bExe = b.executable?.toLowerCase() || fileOf(b.path);
	if (!aExe || !bExe) return false;
	return normExe(aExe) === normExe(bExe);
}

const fileOf = (p: string) =>
	(p.split("/").pop()?.split("\\").pop()?.toLowerCase() || "").replace(/\.lnk$/, "");

// Shell application ids (AUMIDs) identify one specific app; two different PWAs
// running in the same browser must never be matched by their shared exe name.
const isIdentifier = (p: string) => !p.includes("/") && !p.includes("\\");

// Resolve the configured start-button icon to a public asset, or to the data
// URI of a user-uploaded icon (stored with a "custom:" prefix).
// Task View's glyph: a window in front of another, as on the taskbar.
function TaskViewIcon() {
	return (
		<svg viewBox="0 0 24 24" fill="none" strokeWidth="1.8" strokeLinecap="round">
			<rect x="3.5" y="7.5" width="13" height="13" rx="3" />
			<path d="M8 3.5h9.5a3 3 0 0 1 3 3V16" />
		</svg>
	);
}

function resolveStartIcon(startIcon: string): string {
	if (startIcon === "bloom-colorful") return "/bloom-colorful.png";
	if (startIcon === "bloom-golden") return "/bloom-golden.png";
	if (startIcon === "bloom-biscuit") return "/bloom-biscuit.png";
	if (startIcon === "windows") return "/windows-11.png";
	if (startIcon.startsWith("custom:")) return startIcon.slice("custom:".length);
	return "/bloom.png";
}

// Stable module-level constants so object references never change between renders,
// preventing Framer Motion from re-triggering animations on every re-render.
const ITEM_ENTRY_TRANSITION = {
	opacity: { duration: 0.15, delay: 0.15 },
	scale: { type: "spring" as const, stiffness: 400, damping: 25, delay: 0.15 }
};
const ITEM_INITIAL = { opacity: 0, scale: 0 };
const ITEM_ANIMATE = { opacity: 1, scale: 1 };
const ITEM_EXIT = { opacity: 0, scale: 0 };

// One dot per open window, capped at three.
function WindowDots({ count, background }: { count: number; background?: boolean }) {
	useTranslation();
	return (
		<div
			className="window-dots"
			role="img"
			aria-label={
				background ? t("ui.dock.runningInBackground") : tCount("ui.dock.countOpenWindows", count)
			}
		>
			{Array.from({ length: background ? 1 : Math.min(Math.max(count, 1), 3) }, (_, i) => (
				<div key={i} className={`active-indicator${background ? " background-indicator" : ""}`} />
			))}
		</div>
	);
}

const Dock = memo(function Dock() {
	useTranslation();
	const monitorContext = useWindowMonitorContext();
	const monitorId = monitorContext?.monitor.id ?? null;
	// Until the backend reports otherwise, the base dock is on the primary
	// display; extra docks report their display through `monitor-changed`.
	const isPrimaryDock = monitorContext ? monitorContext.is_primary : true;

	useEffect(() => {
		return initTheme();
	}, []);

	const [pinnedApps, setPinnedApps] = useState<AppInfo[]>([]);
	const pinsRef = useRef<AppInfo[] | null>(null);
	const [dockLayout, setDockLayoutState] = useState<DockLayout>(() => emptyDockLayout());
	const layoutRef = useRef<DockLayout>(emptyDockLayout());
	const pinWriteRef = useRef(Promise.resolve());
	const reorderingPins = useRef(false);
	const refreshAfterReorder = useRef<(() => void) | null>(null);

	const setDockLayout = (layout: DockLayout) => {
		layoutRef.current = layout;
		setDockLayoutState(layout);
	};

	/** Applies pins + layout together, reconciling stale folder members and
	 * keeping the flat pinned order in step with the top-level layout. */
	const applyDockState = (apps: AppInfo[], layout: DockLayout) => {
		const reconciled = reconcileDockLayout(
			layout,
			apps.map((app) => itemKey(app))
		);
		const byKey = new Map(apps.map((app) => [itemKey(app), app]));
		const ordered = orderedPinKeys(
			reconciled,
			apps.map((app) => itemKey(app))
		)
			.map((key) => byKey.get(key))
			.filter((app): app is AppInfo => !!app);
		pinsRef.current = ordered;
		setPinnedApps(ordered);
		setDockLayout(reconciled);
		return { apps: ordered, layout: reconciled };
	};

	const persistDockState = (apps: AppInfo[], layout: DockLayout) => {
		// Writes go to the same files. Let older writes finish before newer ones.
		pinWriteRef.current = pinWriteRef.current
			.then(async () => {
				await invoke<void>("save_pinned_apps", { apps });
				const json = serializeDockLayout(layout);
				localStorage.setItem(DOCK_FOLDERS_SETTING, json);
				await invoke<void>("save_setting", { key: DOCK_FOLDERS_SETTING, value: json });
			})
			.catch((error: unknown) => {
				console.error("Failed to save dock pins:", error);
				showActionError(t("dock.toast.actionFailed"));
			});
	};

	const updatePins = (apps: AppInfo[], persist = true, layoutOverride?: DockLayout) => {
		const applied = applyDockState(apps, layoutOverride ?? layoutRef.current);
		if (persist) persistDockState(applied.apps, applied.layout);
		return applied;
	};

	const updateDockLayout = (layout: DockLayout, persist = true) => {
		const applied = applyDockState(pinsRef.current ?? [], layout);
		if (persist) persistDockState(applied.apps, applied.layout);
		return applied;
	};
	const [activeApps, setActiveApps] = useState<AppInfo[]>([]);
	const [trayApps, setTrayApps] = useState<TrayApp[]>([]);
	const iconsRef = useRef<Record<string, string>>({});
	const pendingIconsRef = useRef(new Set<string>());
	// Keys whose icon was fetched at dock size (256 px). The tray popup fetches the
	// smaller shell icon, so an app pinned after showing there fetches again.
	const largeIconKeysRef = useRef(new Set<string>());
	const iconGenerationRef = useRef(0);
	const [, setIconsTick] = useState(0);
	const [dockMode, setDockMode] = useState(() => {
		const raw = localStorage.getItem("bloom-dock-mode") || "smart";
		if (raw === "auto-hide") return "smart";
		return raw;
	});
	const [dockMonitorModes, setDockMonitorModes] = useState<MonitorModeOverrides>(() =>
		parseMonitorModes(localStorage.getItem(DOCK_MONITOR_MODES_KEY))
	);
	const effectiveDockMode = resolveBehaviorMode(dockMode, dockMonitorModes, monitorId, "smart");
	const [dockPreviewEnabled, setDockPreviewEnabled] = useState(
		() => localStorage.getItem("bloom-dock-preview-enabled") !== "false"
	);
	const [dockShowBackgroundApps, setDockShowBackgroundApps] = useState(
		() => localStorage.getItem("bloom-dock-show-background-apps") !== "false"
	);
	const [dockPerMonitorApps, setDockPerMonitorApps] = useState(
		() => localStorage.getItem(DOCK_PER_MONITOR_APPS_KEY) !== "false"
	);
	const [dockShowHiddenIcons, setDockShowHiddenIcons] = useState(
		() => localStorage.getItem("bloom-dock-show-hidden-icons") === "true"
	);
	const [hiddenBackgroundPaths, setHiddenBackgroundPaths] = useState<string[]>(() =>
		parseHiddenBackgroundPaths(localStorage.getItem("bloom-dock-hidden-background-paths"))
	);
	const [edgeShineEnabled, setEdgeShineEnabled] = useState(
		() => localStorage.getItem("bloom-edge-shine-enabled") !== "false"
	);
	const [dockIconOnly, setDockIconOnly] = useState(
		() => localStorage.getItem("bloom-dock-icon-only") === "true"
	);
	const [dockSeparatorEnabled, setDockSeparatorEnabled] = useState(
		() => localStorage.getItem("bloom-dock-separator-enabled") !== "false"
	);
	const [dockAdaptive, setDockAdaptive] = useState(
		() => localStorage.getItem("bloom-dock-adaptive") === "true"
	);
	const [dockTaskView, setDockTaskView] = useState(
		() => localStorage.getItem("bloom-dock-task-view") === "true"
	);
	const [startIcon, setStartIcon] = useState(
		() => localStorage.getItem("bloom-start-icon") || "default"
	);
	const [dockExtrasPosition, setDockExtrasPosition] = useState(
		() => localStorage.getItem("bloom-dock-extras-position") || "off"
	);
	const [dockExtras, setDockExtras] = useState<DockExtra[]>([]);
	const [dockExtrasRevision, setDockExtrasRevision] = useState(0);
	const [isMaximized, setIsMaximized] = useState(false);
	const [previewData, setPreviewData] = useState<{
		id: string;
		previews: { hwnd: number; title: string; image: string | null }[];
	} | null>(null);
	const [isDockHovered, setIsDockHovered] = useState(false);
	const [isEdgeHovered, setIsEdgeHovered] = useState(false);
	const [isOverlapped, setIsOverlapped] = useState(false);
	const [systemVisible, setIsVisible] = useState(true);
	const [shellInteraction, setShellInteraction] = useState(false);
	const isVisible = systemVisible || shellInteraction;
	const [showAddPopup, setShowAddPopup] = useState(false);
	const [addTargetFolderId, setAddTargetFolderId] = useState<string | null>(null);
	const [showTrayPopup, setShowTrayPopup] = useState(false);
	const [trayTooltip, setTrayTooltip] = useState<{ name: string; left: number; top: number } | null>(null);
	const [openFolderId, setOpenFolderId] = useState<string | null>(null);
	const [renamingFolderId, setRenamingFolderId] = useState<string | null>(null);
	const [folderAnchorX, setFolderAnchorX] = useState(0);
	const [folderAnchorY, setFolderAnchorY] = useState(0);
	const [folderMorphingIds, setFolderMorphingIds] = useState<string[]>([]);
	const folderMorphTimersRef = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());
	const [folderDropTarget, setFolderDropTargetState] = useState<string | null>(null);
	const folderDropTargetRef = useRef<string | null>(null);
	const setFolderDropTarget = (id: string | null) => {
		folderDropTargetRef.current = id;
		setFolderDropTargetState((prev) => (prev === id ? prev : id));
	};
	const folderPanelRef = useRef<HTMLDivElement>(null);
	const folderOpenedByDragRef = useRef(false);
	const folderFocusActivatedRef = useRef(false);
	const folderHoverTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
	const openFolder = dockLayout.folders.find((folder) => folder.id === openFolderId) ?? null;
	const folderOpen = !!openFolder;
	const popupOpen = showAddPopup || showTrayPopup || folderOpen;
	const [nativeMenuOpen, setNativeMenuOpen] = useState(false);
	const [contextMenu, setContextMenu] = useState<{
		x: number;
		y: number;
		app: AppInfo | null;
		extra?: DockExtra | null;
		taskView?: boolean;
		/** For an app: the folder it lives in. For a folder menu: the folder. */
		folderId?: string;
	} | null>(null);
	const [activeSubmenu, setActiveSubmenu] = useState<string | null>(null);
	const [activeOrder, setActiveOrder] = useState<string[]>([]);
	const observedTrayPathsRef = useRef(new Set<string>());
	const [isDragging, setIsDragging] = useState(false);
	const [hoveredApp, setHoveredApp] = useState<string | null>(null);
	const [pressedApp, setPressedApp] = useState<string | null>(null);
	const [isReady, setIsReady] = useState(false);
	const [isImpacted, setIsImpacted] = useState(false);
	const [isExpanded, setIsExpanded] = useState(false);
	const [startupAnimating, setStartupAnimating] = useState(false);
	const [customIcons, setCustomIcons] = useState<Record<string, string>>({});
	const [toast, setToast] = useState<string | null>(null);
	const iconPickerTargetRef = useRef<string | null>(null);
	const toastTimerRef = useRef<any>(null);
	const showDockToast = (message: string, duration = 4000) => {
		if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
		setToast(message);
		toastTimerRef.current = setTimeout(() => setToast(null), duration);
	};
	const canAddToFolder = (folderId: string, keys: string[]): boolean => {
		const folder = layoutRef.current.folders.find((entry) => entry.id === folderId);
		if (!folder) return false;
		if (canAddAppsToFolder(folder, keys)) return true;
		showDockToast(t("dock.folders.full"));
		return false;
	};
	const dockRef = useRef<HTMLDivElement>(null);
	const trayButtonRef = useRef<HTMLButtonElement>(null);
	const [trayPopupLayout, setTrayPopupLayout] = useState({ left: 0, width: 0 });
	const [popupBottom, setPopupBottom] = useState(56);
	const topItemsRef = useRef<TopEntry[]>([]);
	const handleAppClickRef = useRef<(app: AppInfo) => void>(() => {});
	const handleFolderActivateRef = useRef<(folderId: string) => void>(() => {});
	const openFolderIdRef = useRef<string | null>(null);
	const draggingTopRef = useRef<DraggedTop | null>(null);
	const [draggingTopToken, setDraggingTopToken] = useState<string | null>(null);
	const topDragClickGuardRef = useRef(false);
	const [dragGapIndex, setDragGapIndex] = useState<number | null>(null);
	const dragGapIndexRef = useRef<number | null>(null);
	const dragRemainingCentersRef = useRef<number[]>([]);
	const dragGhostRef = useRef<HTMLDivElement>(null);
	const dragGhostPosRef = useRef({ left: 0, top: 0 });
	const dragSessionRef = useRef<{
		pointerId: number;
		startX: number;
		startY: number;
		grabX: number;
		top: number;
		moved: boolean;
		dragged: DraggedTop;
	} | null>(null);
	const [mergeTargetKey, setMergeTargetKeyState] = useState<string | null>(null);
	const mergeTargetRef = useRef<string | null>(null);
	const mergeCandidateRef = useRef<string | null>(null);
	const mergeHoverTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
	const setMergeTarget = (key: string | null) => {
		mergeTargetRef.current = key;
		setMergeTargetKeyState((prev) => (prev === key ? prev : key));
	};
	const clearMergeHover = () => {
		if (mergeHoverTimerRef.current) {
			clearTimeout(mergeHoverTimerRef.current);
			mergeHoverTimerRef.current = null;
		}
		mergeCandidateRef.current = null;
		setMergeTarget(null);
	};
	// The interface scale is applied as webview zoom, so the dock is laid out and
	// rasterized at its real size. Scaling it with a CSS transform left icons
	// blurry while idle (#477). The layout code below still divides by `scale`
	// from when the dock used that transform; with webview zoom the CSS pixel
	// grid already matches the screen, so it stays 1.
	const [userScale, setScale] = useState(() =>
		parseFloat(localStorage.getItem("bloom-scale") || "1.0")
	);
	const scale = 1;
	useEffect(() => {
		getCurrentWebview()
			.setZoom(userScale)
			.catch(() => {});
	}, [userScale]);
	const [viewportWidth, setViewportWidth] = useState(() => window.innerWidth);
	const [viewportHeight, setViewportHeight] = useState(() => window.innerHeight);
	const updateDockRectRef = useRef<() => void>(() => {});

	useEffect(() => {
		const onResize = () => {
			setViewportWidth(window.innerWidth);
			setViewportHeight(window.innerHeight);
		};
		window.addEventListener("resize", onResize);
		return () => window.removeEventListener("resize", onResize);
	}, []);

	// Measure the dock pill when the popup opens; the card tucks ~14px
	// behind the pill (which paints above it), so the seam stays fused even
	// if the measurement is off by a few px at some scale. Layout effect so
	// the popup never paints at a stale height and then jumps.
	useLayoutEffect(() => {
		if (!popupOpen) return;
		const h = dockRef.current?.getBoundingClientRect().height ?? 0;
		if (h <= 0) return;
		const next = h / (scale || 1) - 14;
		setPopupBottom((prev) => (Math.abs(prev - next) < 0.5 ? prev : next));
	}, [popupOpen, scale, viewportWidth, viewportHeight]);

	const isCurrentlyHovered = isDockHovered || isEdgeHovered;
	const [interactionState, setInteractionState] = useState<"active" | "grace" | "none">("none");
	const isAnyInteraction = isCurrentlyHovered || !!contextMenu || popupOpen || nativeMenuOpen;

	const previewTimerRef = useRef<any>(null);
	const isPreviewHoveredRef = useRef(false);
	const hoveredAppRef = useRef<string | null>(null);

	useEffect(() => {
		if (isAnyInteraction) {
			setInteractionState("active");
		} else if (interactionState !== "none") {
			setInteractionState("grace");
			const timer = setTimeout(() => setInteractionState("none"), 800);
			return () => clearTimeout(timer);
		}
	}, [isAnyInteraction]);

	const onboardingReveal = useOnboardingReveal("dock");
	const isHidden =
		!onboardingReveal &&
		!startupAnimating &&
		((effectiveDockMode === "smart" && isOverlapped && interactionState === "none") ||
			(effectiveDockMode === "peek" && interactionState === "none"));

	// Adaptive mode (fixed dock only): stretch into a full-width taskbar while a
	// standard maximized window is in the foreground, so the reserved strip no
	// longer looks like a cut-out around the centered pill.
	const isAdaptive =
		dockAdaptive &&
		effectiveDockMode === "fixed" &&
		isMaximized &&
		isExpanded &&
		!isHidden &&
		isVisible;
	// Nearly full width — 24px margin per side at the visual (scaled) size.
	// Pre-transform: visual = width * scale, so width = (viewport - 48*scale) / scale.
	const adaptiveWidth = (viewportWidth - 48 * scale) / scale;

	useEffect(() => {
		let cleared = false;

		const checkVisibility = async (): Promise<boolean> => {
			try {
				const { getCurrentWebviewWindow } = await import("@tauri-apps/api/webviewWindow");
				const visible = await getCurrentWebviewWindow().isVisible();
				if (visible) {
					setStartupAnimating(true);
					setIsReady(true);
					setTimeout(() => setIsImpacted(true), 280);
					setTimeout(() => setIsExpanded(true), 350);
					setTimeout(() => setStartupAnimating(false), 1500);
					return true;
				}
			} catch (_) {}
			return false;
		};

		// Keep polling until visible — no time cap, since the dock can be
		// enabled at runtime from settings after any delay.
		const interval = setInterval(async () => {
			if (cleared) return;
			if (await checkVisibility()) {
				clearInterval(interval);
				cleared = true;
			}
		}, 200);

		// Also attempt immediately
		checkVisibility().then((ok) => {
			if (ok) {
				clearInterval(interval);
				cleared = true;
			}
		});

		return () => {
			clearInterval(interval);
			cleared = true;
		};
	}, []);

	useEffect(() => {
		let lastGeometry = "";
		const updateRect = () => {
			if (dockRef.current) {
				const rect = dockRef.current.getBoundingClientRect();
				const hasPreview = !!previewData;
				const content = dockRef.current.querySelector<HTMLElement>(".dock-reorder-container");
				const style = getComputedStyle(dockRef.current);
				const overlap = content
					? dockOverlapSpan(
							window.innerWidth,
							content.scrollWidth,
							parseFloat(style.paddingLeft) + parseFloat(style.paddingRight),
							scale
						)
					: null;
				const geometry = {
					rect: {
						x: Math.round(rect.x) - (hasPreview ? 500 : 0),
						y: Math.round(rect.y) - (hasPreview ? 320 : 0),
						width: Math.round(rect.width) + (hasPreview ? 1000 : 0),
						height: Math.round(rect.height) + (hasPreview ? 320 : 0)
					},
					overlapRect: overlap
						? { ...overlap, y: Math.round(rect.y), height: Math.round(rect.height) }
						: null,
					scale: window.devicePixelRatio
				};
				const key = JSON.stringify(geometry);
				if (key !== lastGeometry) {
					lastGeometry = key;
					invoke("update_dock_rect", geometry).catch(() => {
						if (lastGeometry === key) lastGeometry = "";
					});
				}
			}
		};

		updateDockRectRef.current = updateRect;
		updateRect();
		window.addEventListener("resize", updateRect);
		const observer = new ResizeObserver(updateRect);
		if (dockRef.current) observer.observe(dockRef.current);
		const content = dockRef.current?.querySelector(".dock-reorder-container");
		if (content) observer.observe(content);

		return () => {
			updateDockRectRef.current = () => {};
			window.removeEventListener("resize", updateRect);
			observer.disconnect();
		};
	}, [
		pinnedApps,
		activeApps,
		isHidden,
		isExpanded,
		previewData,
		scale,
		userScale,
		monitorId,
		viewportWidth,
		viewportHeight
	]);

	useEffect(() => {
		let disposed = false;
		let refreshRequest = 0;
		const refreshPins = () => {
			const request = ++refreshRequest;
			void refreshDockPins(
				() => {
					if (disposed || request !== refreshRequest) return null;
					// A migrated identity changes Framer's drag keys. Apply it after the drop.
					if (reorderingPins.current) {
						refreshAfterReorder.current = refreshPins;
						return null;
					}
					return pinsRef.current;
				},
				(apps) => invoke<AppInfo[]>("refresh_pinned_apps", { apps }),
				(apps) => {
					const previous = pinsRef.current ?? [];
					const keyMap = new Map<string, string>();
					apps.forEach((app, index) => {
						const before = previous[index];
						if (before) keyMap.set(itemKey(before), itemKey(app));
					});
					updatePins(apps, true, remapLayoutKeys(layoutRef.current, keyMap));
					apps.forEach((app) => fetchIcon(app.path, app.name, undefined, true));
				}
			).catch(console.error);
		};
		const init = async () => {
			const settings: any = await invoke("load_settings").catch(() => ({}));
			if (await reloadIfMirrorWasStale(settings)) return;
			const getVal = (key: string, fallback: string | null = null) => {
				const val = settings[key];
				if (val !== undefined && val !== null) return String(val);
				const local = localStorage.getItem(key);
				if (local !== null) return local;
				return fallback;
			};

			setLocale(resolveLanguage(getVal("bloom-language")));

			const dMode = getVal("bloom-dock-mode", "smart");
			if (dMode) {
				const mapped = dMode === "auto-hide" ? "smart" : dMode;
				setDockMode(mapped);
			}
			setDockMonitorModes(parseMonitorModes(getVal(DOCK_MONITOR_MODES_KEY, "{}")));

			const preview = getVal("bloom-dock-preview-enabled", "true");
			setDockPreviewEnabled(preview === "true");
			setDockShowBackgroundApps(getVal("bloom-dock-show-background-apps") !== "false");
			setDockPerMonitorApps(getVal(DOCK_PER_MONITOR_APPS_KEY, "true") !== "false");
			setDockShowHiddenIcons(getVal("bloom-dock-show-hidden-icons") === "true");
			setHiddenBackgroundPaths(
				parseHiddenBackgroundPaths(getVal("bloom-dock-hidden-background-paths"))
			);
			setEdgeShineEnabled(getVal("bloom-edge-shine-enabled", "true") !== "false");

			const iconOnly = getVal("bloom-dock-icon-only", "false");
			setDockIconOnly(iconOnly === "true");

			const separator = getVal("bloom-dock-separator-enabled", "true");
			setDockSeparatorEnabled(separator === "true");

			const adaptive = getVal("bloom-dock-adaptive", "false");
			setDockAdaptive(adaptive === "true");
			setDockTaskView(getVal("bloom-dock-task-view", "false") === "true");

			const startIconVal = getVal("bloom-start-icon", "default") || "default";
			setStartIcon(startIconVal);

			const extrasPosition = getVal("bloom-dock-extras-position", "off");
			if (extrasPosition) setDockExtrasPosition(extrasPosition);

			const scaleVal = getVal("bloom-scale");
			if (scaleVal !== null) setScale(parseFloat(scaleVal));

			const storedFolders = parseDockLayout(getVal(DOCK_FOLDERS_SETTING));
			const pinned = await invoke<AppInfo[]>("load_pinned_apps", { raw: true });
			if (disposed || pinsRef.current) return;
			applyDockState(
				pinned.map((a) => ({ ...a, is_pinned: true })),
				storedFolders
			);
			refreshPins();
			pinned.forEach((app) => fetchIcon(app.path, app.name, undefined, true));

			// Warm the installed-apps cache in the background so the add-app
			// popup opens with data ready instead of waiting on the scan.
			invoke<AppInfo[]>("get_installed_apps").catch(() => {});

			// Load custom icons
			try {
				const icons = await invoke<Record<string, string>>("get_custom_icons");
				setCustomIcons(icons);
			} catch (_) {}
		};
		init();

		// The installed-apps scan finishes after the first load; pins saved under
		// their executable's name then get their Start menu name, and web apps
		// pinned as their browser get the web app's id.
		const unlistenInstalledApps = listen("installed-apps-updated", () => {
			refreshPins();
		});

		// Pins are shared by every display's dock; when another window adds,
		// removes or reorders pins, reload the saved order and apply it to the
		// current folder layout without writing back.
		const unlistenPinnedChanged = listen("pinned-apps-changed", () => {
			if (disposed || reorderingPins.current) return;
			invoke<AppInfo[]>("load_pinned_apps", { raw: true })
				.then((stored) => {
					if (disposed || reorderingPins.current) return;
					const next = stored.map((app) => ({ ...app, is_pinned: true }));
					const current = pinsRef.current ?? [];
					const sameKeys =
						next.length === current.length &&
						next.every((app, index) => itemKey(app) === itemKey(current[index]));
					if (!sameKeys) updatePins(next, false, layoutRef.current);
				})
				.catch((error) => console.error("Failed to reload dock pins:", error));
		});

		const unlistenOverlap = listen<boolean>("dock-overlap", (event) => {
			setIsOverlapped(event.payload);
		});

		const unlistenEdgeHover = listen<boolean>("dock-edge-hover", (event) => {
			setIsEdgeHovered(event.payload);
		});

		const unlistenVisibility = listen<boolean>("visibility-change", (event) => {
			setIsVisible(event.payload);
		});

		const unlistenMaximized = listen<boolean>("dock-maximized", (event) => {
			setIsMaximized(event.payload);
		});

		return () => {
			disposed = true;
			unlistenOverlap.then((f) => f());
			unlistenInstalledApps.then((f) => f());
			unlistenPinnedChanged.then((f) => f());
			unlistenEdgeHover.then((f) => f());
			unlistenVisibility.then((f) => f());
			unlistenMaximized.then((f) => f());
		};
	}, []);

	useSettingsSync({
		"bloom-dock-mode": setDockMode,
		[DOCK_MONITOR_MODES_KEY]: {
			set: (value) => setDockMonitorModes(parseMonitorModes(value)),
			defaultValue: "{}"
		},
		"bloom-dock-preview-enabled": setDockPreviewEnabled,
		"bloom-dock-show-background-apps": { set: setDockShowBackgroundApps, defaultValue: true },
		[DOCK_PER_MONITOR_APPS_KEY]: { set: setDockPerMonitorApps, defaultValue: true },
		"bloom-dock-show-hidden-icons": { set: setDockShowHiddenIcons, defaultValue: false },
		"bloom-dock-hidden-background-paths": {
			set: (value) => setHiddenBackgroundPaths(parseHiddenBackgroundPaths(value)),
			defaultValue: []
		},
		"bloom-edge-shine-enabled": setEdgeShineEnabled,
		"bloom-dock-icon-only": setDockIconOnly,
		"bloom-dock-separator-enabled": setDockSeparatorEnabled,
		"bloom-dock-adaptive": setDockAdaptive,
		"bloom-dock-task-view": setDockTaskView,
		"bloom-start-icon": setStartIcon,
		"bloom-scale": setScale,
		"bloom-language": {
			set: (value) => setLocale(resolveLanguage(String(value))),
			defaultValue: "system"
		},
		"bloom-dock-extras-position": setDockExtrasPosition,
		"bloom-dock-extras-drives": () => setDockExtrasRevision((r) => r + 1),
		"bloom-dock-extras-recycle-bin": () => setDockExtrasRevision((r) => r + 1),
		"bloom-dock-extras-hidden-drives": () => setDockExtrasRevision((r) => r + 1),
		"bloom-dock-extras-folders": () => setDockExtrasRevision((r) => r + 1),
		"bloom-dock-extras-custom-folders": () => setDockExtrasRevision((r) => r + 1),
		[DOCK_FOLDERS_SETTING]: (value) => {
			const parsed = parseDockLayout(value);
			const reconciled = reconcileDockLayout(
				parsed,
				(pinsRef.current ?? []).map(itemKey)
			);
			if (serializeDockLayout(reconciled) !== serializeDockLayout(layoutRef.current)) {
				// External edit: keep pins in the new layout order without writing back.
				applyDockState(pinsRef.current ?? [], reconciled);
			}
		}
	});

	useEffect(() => {
		if (dockExtrasPosition === "off") {
			setDockExtras([]);
			return;
		}
		let stopped = false;
		let loadSeq = 0;
		const load = async () => {
			const seq = ++loadSeq;
			try {
				const extras = await invoke<DockExtra[]>("get_dock_extras");
				// A slow load must never overwrite a newer one that already landed.
				if (!stopped && seq === loadSeq) setDockExtras(extras);
			} catch (e) {
				console.error("Failed to load dock extras:", e);
			}
		};
		load();

		// Drives can be plugged in or removed at any time; converge like the
		// window list does instead of trusting a one-shot fetch.
		const interval = setInterval(load, 10000);
		return () => {
			stopped = true;
			clearInterval(interval);
		};
	}, [dockExtrasPosition, dockExtrasRevision]);

	useEffect(() => {
		let pollSeq = 0;
		let stopped = false;

		const poll = async () => {
			if (isDragging) return;
			const seq = ++pollSeq;
			let windows: AppInfo[];
			let tray: TrayApp[];
			try {
				[windows, tray] = await Promise.all([
					invoke<AppInfo[]>("get_active_windows"),
					invoke<TrayApp[]>("get_tray_apps").catch(() => [])
				]);
			} catch (error) {
				console.error("Failed to refresh dock apps:", error);
				return;
			}
			// Ignore responses that arrive out of order: an older poll must never
			// overwrite a newer state, which would resurrect closed apps.
			if (stopped || seq !== pollSeq) return;
			setTrayApps((prev) => (JSON.stringify(prev) === JSON.stringify(tray) ? prev : tray));
			const selected = selectDockTrayApps(windows, tray, observedTrayPathsRef.current, (app) =>
				pinnedApps.some((pinned) =>
					isSameApp(pinned, {
						name: app.name,
						path: app.path,
						icon: null,
						is_running: true,
						executable: fileOf(app.path)
					})
				)
			);
			observedTrayPathsRef.current = selected.observed;
			const merged = mergeTrayApps(windows, selected.visible);
			// Background/tray-only apps belong to the primary dock in
			// per-display list mode; pinned apps stay on every dock.
			const running =
				dockPerMonitorApps && !isPrimaryDock
					? merged.filter((app) => !app.is_background)
					: merged;
			setActiveApps((prev) => (sameRunningApps(prev, running) ? prev : running));

			setActiveOrder((prev) => {
				const newPaths = running.map((r) => appIdentity(r.path, r.executable, r.name));
				const existingPaths = prev.filter((p) => newPaths.includes(p));
				const addedPaths = newPaths.filter((p) => !prev.includes(p));
				const next = [...existingPaths, ...addedPaths];
				return next.length === prev.length && next.every((path, i) => path === prev[i])
					? prev
					: next;
			});

			pinnedApps.forEach((app) => fetchIcon(app.path, app.name, undefined, true));
			running.forEach((app) => fetchIcon(app.path, app.name, app.hwnd, true));
		};

		poll();

		const unlistenWindowChange = listen("windows-changed", () => {
			poll();
		});
		const unlistenDockApps = listen("dock-apps-changed", () => {
			poll();
		});

		// Safety net: even if a window event is missed, converge on the real state
		const interval = setInterval(poll, 10000);

		return () => {
			stopped = true;
			clearInterval(interval);
			unlistenWindowChange.then((f) => f());
			unlistenDockApps.then((f) => f());
		};
	}, [isDragging, pinnedApps, monitorId, dockPerMonitorApps, isPrimaryDock]);

	const fetchIcon = async (path: string, name?: string, hwnd?: number, large = false) => {
		// This is an internal launch target, not an executable the shell can resolve.
		if (path === "bloom-settings") return;
		const isHost = isBrowserHost(path);
		const cacheKey =
			isHost && name ? `${path}:${name.toLowerCase()}` : hwnd ? `${path}-${hwnd}` : path;

		const cached = iconsRef.current[cacheKey] && (!large || largeIconKeysRef.current.has(cacheKey));
		if (cached || pendingIconsRef.current.has(cacheKey)) return;
		pendingIconsRef.current.add(cacheKey);
		const generation = iconGenerationRef.current;
		try {
			const icon = await invoke<string | null>("get_app_icon", {
				path,
				name: name || null,
				hwnd: hwnd || null,
				large
			});
			if (icon && generation === iconGenerationRef.current) {
				iconsRef.current[cacheKey] = icon;
				if (large) largeIconKeysRef.current.add(cacheKey);
				if (!isHost) iconsRef.current[path] = icon;
				setIconsTick((t) => t + 1);
			}
		} catch (e) {
			console.error(`Failed to fetch icon for ${path}:`, e);
		} finally {
			// Window changes and the existing poll retry missing icons. Only an
			// actual in-flight request is excluded; no timer can retain a stale HWND.
			if (generation === iconGenerationRef.current) pendingIconsRef.current.delete(cacheKey);
		}
	};

	const handleClearIconCache = async () => {
		try {
			await invoke("clear_icon_cache");
			iconGenerationRef.current += 1;
			pendingIconsRef.current.clear();
			largeIconKeysRef.current.clear();
			iconsRef.current = {};
			setIconsTick((t) => t + 1);
			pinnedApps.forEach((app) => fetchIcon(app.path, app.name, undefined, true));
		} catch (e) {
			console.error("Failed to clear icon cache:", e);
		}
	};

	const handleIconFileSelect = async (e: React.ChangeEvent<HTMLInputElement>) => {
		const file = e.target.files?.[0];
		const target = iconPickerTargetRef.current;
		if (!file || !target) return;

		const reader = new FileReader();
		reader.onload = async () => {
			const dataUri = reader.result as string;
			try {
				const newIcon = await invoke<string>("set_custom_icon", {
					cacheKey: target,
					iconData: dataUri
				});
				setCustomIcons((prev) => ({ ...prev, [target]: newIcon }));
			} catch (err) {
				const msg = typeof err === "string" ? err : t("dock.toast.setIconFailed");
				if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
				setToast(msg);
				toastTimerRef.current = setTimeout(() => setToast(null), 4000);
			}
		};
		reader.readAsDataURL(file);
		e.target.value = "";
	};

	const handleRemoveCustomIcon = async (app: AppInfo) => {
		try {
			await invoke("remove_custom_icon", { path: app.path, name: app.name || null });
			const isHost = isBrowserHost(app.path);
			const ck =
				isHost && app.name
					? `${app.path}:${app.name.toLowerCase()}`
					: app.hwnd
						? `${app.path}-${app.hwnd}`
						: app.path;
			setCustomIcons((prev) => {
				const next = { ...prev };
				delete next[ck];
				delete next[app.path];
				return next;
			});
			// Invalidate only this app's cached icon and re-fetch only this app
			delete iconsRef.current[ck];
			delete iconsRef.current[app.path];
			if (app.hwnd) delete iconsRef.current[`${app.path}-${app.hwnd}`];
			setIconsTick((t) => t + 1);
			fetchIcon(app.path, app.name, app.hwnd, true);
		} catch (err) {
			console.error("Failed to remove custom icon:", err);
		}
	};

	/** Resolves the image + class for an app's dock icon (shared by the folder
	 * panel, its auto mosaic and dragged cards). */
	const resolveAppIcon = (app: AppInfo): ResolvedIcon | null => {
		const isHost = isBrowserHost(app.path);
		const cacheKey = isHost
			? `${app.path}:${app.name.toLowerCase()}`
			: app.hwnd
				? `${app.path}-${app.hwnd}`
				: app.path;
		// Running host items must not use the shared path fallback: the browser
		// and its PWAs share one path, so it would leak one item's icon.
		const allowPathFallback = !isHost || !app.is_running;
		const icon =
			customIcons[cacheKey] ||
			(allowPathFallback && customIcons[app.path]) ||
			iconsRef.current[dockIconKey(app, isHost)] ||
			iconsRef.current[cacheKey] ||
			(allowPathFallback && iconsRef.current[app.path]) ||
			app.icon ||
			(app.path === "bloom-settings" ? "/bloom-settings-sliders.png" : undefined);
		if (!icon) return null;
		const isBloomOrSettings =
			app.name.toLowerCase() === "settings" ||
			app.name.toLowerCase() === "bloom" ||
			app.path.toLowerCase().includes("bloom.exe");
		const className =
			icon === "/bloom-settings-sliders.png"
				? "bloom-settings-icon"
				: isBloomOrSettings && app.path !== "bloom-settings"
					? "bloom-icon-img"
					: undefined;
		return { src: icon, className };
	};

	const clearFolderCustomIcon = async (folderId: string) => {
		const key = folderIconKey(folderId);
		try {
			await invoke("remove_custom_icon", { path: key, name: null });
		} catch (error) {
			console.error("Failed to remove folder icon:", error);
		}
		setCustomIcons((prev) => {
			if (!(key in prev)) return prev;
			const next = { ...prev };
			delete next[key];
			return next;
		});
	};

	// A preview is hover UI, not a panel. Activating its app or one of its
	// thumbnails dismisses it, and clearing the hover state keeps a later
	// dock-items refresh from re-opening it while the pointer stays on the
	// icon. Leaving and re-entering the icon starts a fresh hover.
	const dismissPreview = useCallback(() => {
		if (previewTimerRef.current) {
			clearTimeout(previewTimerRef.current);
			previewTimerRef.current = null;
		}
		isPreviewHoveredRef.current = false;
		hoveredAppRef.current = null;
		setPreviewData(null);
		setHoveredApp(null);
		setPressedApp(null);
	}, []);

	const handleClosePreview = async (e: React.MouseEvent, hwnd: number) => {
		e.stopPropagation();
		try {
			await invoke("close_window", { hwnd });
			// Windows can reject or defer WM_CLOSE. The window list removes
			// the card only when that window disappears from the dock.
		} catch (err) {
			console.error("Failed to close window:", err);
			showActionError(t("dock.toast.actionFailed"));
		}
	};

	const handlePreviewActivate = (e: React.MouseEvent, hwnd: number) => {
		e.stopPropagation();
		dismissPreview();
		invoke("focus_window", { hwnd }).catch((error) => {
			console.error("Failed to focus window:", error);
		});
	};

	const handleAppClick = async (app: AppInfo) => {
		dismissPreview();
		if (openFolderId) closeFolder();
		try {
			if (app.path === "start") {
				await invoke("open_app", { appName: "start" });
			} else if (app.is_background && app.tray_ids?.length) {
				await activateTrayApp(app.tray_ids);
			} else if (app.all_hwnds && app.all_hwnds.length > 1) {
				// Several windows: bring the most recent forward, then cycle.
				await invoke("focus_app_windows", { hwnds: app.all_hwnds.map(([hwnd]) => hwnd) });
			} else if (app.hwnd) {
				await invoke("focus_window", { hwnd: app.hwnd });
			} else {
				await invoke("open_app", { appName: app.path });
			}
		} catch (e) {
			console.error(`Failed to interact with ${app.name}:`, e);
			showActionError(e);
		}
	};

	const handleNewInstance = async (app: AppInfo) => {
		if (!app || app.path === "start") return;
		dismissPreview();
		try {
			await invoke("launch_new_instance", { appPath: app.path, appName: app.name });
		} catch (e) {
			console.error(`Failed to launch a new instance of ${app.name}:`, e);
		}
	};

	// Middle-click opens a new instance, matching the native taskbar. The
	// mousedown preventDefault suppresses Chromium's autoscroll cursor.
	const handleMiddleClick = (e: React.MouseEvent, app: AppInfo) => {
		if (e.button !== 1) return;
		e.preventDefault();
		e.stopPropagation();
		handleNewInstance(app);
	};

	type PinTarget = { topIndex?: number; folderId?: string };

	/** Resolves an app to its pin shape, converting a browser host window to
	 * the installed web app when needed (as the old pin flow did). */
	const resolvePinForApp = async (app: AppInfo): Promise<AppInfo> => {
		// A web app's window carries the web app's id as its path. One that
		// doesn't (an unusual browser) is its browser's process: pin the
		// installed web app with its name instead.
		let pin = app;
		if (isBrowserHost(app.path) && !isWebAppId(app.path)) {
			const installed = await invoke<AppInfo[]>("get_installed_apps").catch(() => []);
			pin = pinnableApp(app, installed);
			// Not in the list yet (installed a moment ago): scan again, and the
			// pin is repaired when the new list arrives.
			if (pin === app) invoke("refresh_installed_apps").catch(() => {});
		}
		return { ...pin, is_pinned: true, is_running: false, hwnd: undefined };
	};

	/** Pins apps at a top-level slot or inside a folder (the end by default),
	 * skipping apps already pinned at the top level; an app already pinned is
	 * moved into the target folder when one is given. */
	const insertPins = (apps: AppInfo[], target?: PinTarget) => {
		const current = pinsRef.current;
		if (!current) return [];
		const added: AppInfo[] = [];
		const movedExisting: string[] = [];
		for (const app of apps) {
			const existing = [...current, ...added].find((a) => isSameApp(a, app));
			if (existing) {
				if (target?.folderId) movedExisting.push(itemKey(existing));
				continue;
			}
			added.push({ ...app, is_pinned: true, is_running: false, hwnd: undefined });
		}
		const movedKeys = [
			...movedExisting,
			...added.map((app) => itemKey(app))
		];
		if (!movedKeys.length) return [];
		let layout = layoutRef.current;
		if (target?.folderId) {
			if (!canAddToFolder(target.folderId, movedKeys)) return [];
			layout = addAppsToFolderLayout(layout, target.folderId, movedKeys);
		} else {
			const tokens = added.map((app) => ({ kind: "app" as const, key: itemKey(app) }));
			const at =
				target?.topIndex === undefined
					? layout.top.length
					: Math.max(0, Math.min(target.topIndex, layout.top.length));
			layout = {
				...layout,
				top: [...layout.top.slice(0, at), ...tokens, ...layout.top.slice(at)]
			};
		}
		if (added.length) updatePins([...current, ...added], true, layout);
		else updateDockLayout(layout);
		added.forEach((pin) => fetchIcon(pin.path, pin.name, undefined, true));
		return movedKeys;
	};

	/** Pins a running app, as its context menu's Pin does. */
	const pinRunningApp = async (app: AppInfo, target?: PinTarget) => {
		if (!pinsRef.current || app.path === "start") return;
		// Fuzzy guard: the same app pinned via another entry shape (running
		// window vs installed shortcut) must never create a duplicate.
		const existing = pinsRef.current.find((a) => isSameApp(a, app));
		if (existing) {
			if (target?.folderId) {
				const existingKey = itemKey(existing);
				if (!canAddToFolder(target.folderId, [existingKey])) return;
				updateDockLayout(
					addAppsToFolderLayout(layoutRef.current, target.folderId, [existingKey])
				);
			}
			return;
		}
		const pin = await resolvePinForApp(app);
		insertPins([pin], target);
	};

	const togglePin = async (app: AppInfo) => {
		if (!pinsRef.current || app.path === "start") return;
		if (app.is_pinned) {
			updatePins(pinsRef.current.filter((a) => itemKey(a) !== itemKey(app)));
		} else {
			await pinRunningApp(app);
		}
		closeMenu();
	};

	const saveHiddenBackgroundPaths = (paths: string[]) => {
		const normalized = parseHiddenBackgroundPaths(paths);
		setHiddenBackgroundPaths(normalized);
		localStorage.setItem("bloom-dock-hidden-background-paths", JSON.stringify(normalized));
		invoke("save_setting", {
			key: "bloom-dock-hidden-background-paths",
			value: JSON.stringify(normalized)
		}).catch(console.error);
	};

	const toggleHiddenBackground = (app: AppInfo) => {
		const path = app.path.toLowerCase();
		saveHiddenBackgroundPaths(
			hiddenBackgroundPaths.includes(path)
				? hiddenBackgroundPaths.filter((candidate) => candidate !== path)
				: [...hiddenBackgroundPaths, path]
		);
		closeMenu();
	};

	const menuRef = useRef<HTMLDivElement>(null);
	const popupRef = useRef<HTMLDivElement>(null);
	const trayPopupRef = useRef<HTMLDivElement>(null);

	const showActionError = (error: unknown) => {
		if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
		setToast(typeof error === "string" ? error : t("dock.toast.actionFailed"));
		toastTimerRef.current = setTimeout(() => setToast(null), 5000);
	};

	// An app can register several tray icons (NVIDIA Settings and its GPU
	// status, for example). Try them in order until one resolves; stale
	// registry entries reject without changing the app's state.
	const activateTrayApp = async (trayIds: string[]) => {
		let lastError: unknown = null;
		for (const trayId of trayIds) {
			try {
				await invoke("activate_tray_icon", { trayId });
				return;
			} catch (error) {
				lastError = error;
			}
		}
		if (lastError) throw lastError;
	};

	const openTrayMenu = async (trayIds: string | string[]) => {
		const ids = Array.isArray(trayIds) ? trayIds : [trayIds];
		setNativeMenuOpen(true);
		closePopup();
		closeMenu();
		setPreviewData(null);
		let lastError: unknown = null;
		try {
			// DOCK_RECT can still include the preview's padded hit area until
			// the next render. Publish the actual bar before placing its menu.
			const bar = dockRef.current?.getBoundingClientRect();
			if (bar) {
				await invoke("update_dock_rect", {
					rect: {
						x: Math.round(bar.x),
						y: Math.round(bar.y),
						width: Math.round(bar.width),
						height: Math.round(bar.height)
					},
					scale: window.devicePixelRatio
				});
			}
			for (const trayId of ids) {
				try {
					await invoke("show_tray_context_menu", { trayId });
					return;
				} catch (error) {
					lastError = error;
				}
			}
			showActionError(lastError);
		} catch (error) {
			showActionError(error);
		} finally {
			setNativeMenuOpen(false);
		}
	};

	const handleContextMenu = (e: React.MouseEvent, app: AppInfo | null, folderId?: string) => {
		e.stopPropagation();
		e.preventDefault();
		dismissPreview();
		if (!folderId && openFolderId) closeFolder();
		setContextMenu({ x: e.clientX, y: e.clientY, app, folderId });
	};

	const handleFolderContextMenu = (e: React.MouseEvent, folderId: string) => {
		e.stopPropagation();
		e.preventDefault();
		dismissPreview();
		closeFolder();
		setContextMenu({ x: e.clientX, y: e.clientY, app: null, folderId });
	};

	const handleExtraClick = (extra: DockExtra) => {
		if (openFolderId) closeFolder();
		invoke("open_dock_extra", { kind: extra.kind, path: extra.path }).catch(showActionError);
	};

	const handleExtraContextMenu = (e: React.MouseEvent, extra: DockExtra) => {
		e.stopPropagation();
		e.preventDefault();
		setContextMenu({ x: e.clientX, y: e.clientY, app: null, extra });
	};

	const ejectExtra = (extra: DockExtra) => {
		closeMenu();
		invoke("eject_dock_extra", { path: extra.path }).catch(showActionError);
	};

	const removeExtraFromDock = (extra: DockExtra) => {
		const next = removeCustomFolder(
			localStorage.getItem("bloom-dock-extras-custom-folders"),
			extra.path
		);
		localStorage.setItem("bloom-dock-extras-custom-folders", next);
		invoke("save_setting", {
			key: "bloom-dock-extras-custom-folders",
			value: next
		}).catch(console.error);
		closeMenu();
	};

	// Settings > Dock > Drives shows it again.
	const hideDriveFromDock = (extra: DockExtra) => {
		const letter = driveLetter(extra);
		if (!letter) return;
		const next = hideDrive(localStorage.getItem("bloom-dock-extras-hidden-drives"), letter);
		localStorage.setItem("bloom-dock-extras-hidden-drives", next);
		invoke("save_setting", { key: "bloom-dock-extras-hidden-drives", value: next }).catch(
			showActionError
		);
		closeMenu();
	};

	const openTaskView = () => {
		if (openFolderId) closeFolder();
		invoke("open_system_action", { action: "task-view" }).catch(showActionError);
	};

	// Like the taskbar's "Hide Task View button"; Settings turns it back on.
	const hideTaskView = () => {
		setDockTaskView(false);
		localStorage.setItem("bloom-dock-task-view", "false");
		invoke("save_setting", { key: "bloom-dock-task-view", value: "false" }).catch(showActionError);
		closeMenu();
	};

	// Measured before paint: the menu's height depends on which items it shows,
	// so it opens just above the cursor and stays inside the dock window.
	// Positions are in visual pixels; the menu's CSS zoom scales left/top.
	const [menuPos, setMenuPos] = useState<{ left: number; top: number } | null>(null);
	useLayoutEffect(() => {
		if (!contextMenu || !menuRef.current) {
			setMenuPos(null);
			return;
		}
		const margin = 8;
		const r = menuRef.current.getBoundingClientRect();
		setMenuPos({
			left: Math.max(margin, Math.min(contextMenu.x, window.innerWidth - r.width - margin)),
			top: Math.max(margin, contextMenu.y - r.height - margin)
		});
	}, [contextMenu, scale]);

	const closeMenu = () => {
		setContextMenu(null);
		setActiveSubmenu(null);
		invoke("set_menu_open", { open: false, rect: null }).catch(() => {});
	};

	const clearFolderHoverTimer = () => {
		if (folderHoverTimerRef.current) {
			clearTimeout(folderHoverTimerRef.current);
			folderHoverTimerRef.current = null;
		}
	};

	const hideFolderIconDuringMorph = (folderId: string, duration = 210) => {
		const timers = folderMorphTimersRef.current;
		const existing = timers.get(folderId);
		if (existing) clearTimeout(existing);
		setFolderMorphingIds((prev) =>
			prev.includes(folderId) ? prev : [...prev, folderId]
		);
		timers.set(
			folderId,
			setTimeout(() => {
				timers.delete(folderId);
				setFolderMorphingIds((prev) => prev.filter((id) => id !== folderId));
			}, duration)
		);
	};

	const closeFolder = () => {
		const closingId = openFolderIdRef.current ?? openFolderId;
		if (closingId) hideFolderIconDuringMorph(closingId, 170);
		clearFolderHoverTimer();
		folderFocusActivatedRef.current = false;
		setOpenFolderId(null);
		setRenamingFolderId(null);
		setFolderDropTarget(null);
	};

	const closePopup = () => {
		closeFolder();
		setShowAddPopup(false);
		setAddTargetFolderId(null);
		setShowTrayPopup(false);
		setTrayTooltip(null);
		invoke("set_menu_open", { open: false, rect: null }).catch(() => {});
	};

	const openFolderPanel = (
		folderId: string,
		options?: { editing?: boolean; fromDrag?: boolean }
	) => {
		const element = document.querySelector<HTMLElement>(
			`[data-dock-folder-id="${folderId}"]`
		);
		const rect = element?.getBoundingClientRect();
		if (rect) {
			setFolderAnchorX(rect.left + rect.width / 2);
			setFolderAnchorY(rect.bottom);
		} else {
			setFolderAnchorX(window.innerWidth / 2);
			setFolderAnchorY(window.innerHeight - 56);
		}
		clearFolderHoverTimer();
		setContextMenu(null);
		setActiveSubmenu(null);
		setShowAddPopup(false);
		setAddTargetFolderId(null);
		setShowTrayPopup(false);
		setTrayTooltip(null);
		dismissPreview();
		folderOpenedByDragRef.current = !!options?.fromDrag;
		folderFocusActivatedRef.current = false;
		const previousId = openFolderIdRef.current ?? openFolderId;
		if (previousId && previousId !== folderId) {
			hideFolderIconDuringMorph(previousId, 170);
		}
		hideFolderIconDuringMorph(folderId);
		setRenamingFolderId(options?.editing ? folderId : null);
		setOpenFolderId(folderId);
	};

	// Keep the folder panel's arrow over its dock icon as the pinned row
	// shifts (adding/removing apps, resizing, or changing scale).
	useLayoutEffect(() => {
		if (!openFolderId) return;
		const element = document.querySelector<HTMLElement>(
			`[data-dock-folder-id="${openFolderId}"]`
		);
		const rect = element?.getBoundingClientRect();
		if (!rect) return;
		const nextX = rect.left + rect.width / 2;
		setFolderAnchorX((prev) => (Math.abs(prev - nextX) < 0.5 ? prev : nextX));
		setFolderAnchorY((prev) => (Math.abs(prev - rect.bottom) < 0.5 ? prev : rect.bottom));
	}, [openFolderId, dockLayout, pinnedApps, viewportWidth]);

	const toggleFolderPanel = (folderId: string) => {
		if (openFolderId === folderId) closeFolder();
		else openFolderPanel(folderId);
	};

	const openAddAppPopup = (folderId: string | null = null) => {
		clearFolderHoverTimer();
		setContextMenu(null);
		setActiveSubmenu(null);
		setShowTrayPopup(false);
		setTrayTooltip(null);
		setOpenFolderId(null);
		setRenamingFolderId(null);
		setAddTargetFolderId(folderId);
		setShowAddPopup(true);
	};

	const createNewFolder = (options?: {
		items?: string[];
		atTopIndex?: number;
		editing?: boolean;
		open?: boolean;
	}): string => {
		const id = newFolderId(layoutRef.current.folders.map((folder) => folder.id));
		const layout = createFolderLayout(
			layoutRef.current,
			{
				id,
				name: t("dock.folders.newFolderName"),
				items: options?.items ?? []
			},
			options?.atTopIndex
		);
		updateDockLayout(layout);
		if (options?.open !== false) openFolderPanel(id, { editing: options?.editing });
		return id;
	};

	const pinnedKeyFor = (app: AppInfo): string | null => {
		const pin = (pinsRef.current ?? []).find((entry) => isSameApp(entry, app));
		return pin ? itemKey(pin) : null;
	};

	const moveAppToFolderById = (appKey: string, folderId: string) => {
		if (!canAddToFolder(folderId, [appKey])) return;
		updateDockLayout(moveAppToFolderLayout(layoutRef.current, appKey, folderId));
	};

	const removeAppFromFolderById = (appKey: string, folderId?: string) => {
		const folder =
			layoutRef.current.folders.find((entry) =>
				folderId ? entry.id === folderId : entry.items.includes(appKey)
			) ?? layoutRef.current.folders.find((entry) => entry.items.includes(appKey));
		if (!folder) return;
		updateDockLayout(removeAppFromFolderLayout(layoutRef.current, folder.id, appKey));
	};

	const newFolderFromApp = (appKey: string, fromFolderId?: string) => {
		const id = newFolderId(layoutRef.current.folders.map((folder) => folder.id));
		const layout = moveAppToNewFolderLayout(
			layoutRef.current,
			appKey,
			{ id, name: t("dock.folders.newFolderName") },
			fromFolderId
		);
		updateDockLayout(layout);
		setContextMenu(null);
		setActiveSubmenu(null);
		openFolderPanel(id, { editing: true });
	};

	const renameFolderById = (folderId: string, name: string) => {
		updateDockLayout(renameFolderLayout(layoutRef.current, folderId, name));
	};

	const ungroupFolderById = (folderId: string) => {
		updateDockLayout(ungroupFolder(layoutRef.current, folderId));
		if (openFolderId === folderId) closeFolder();
		if (customIcons[folderIconKey(folderId)]) void clearFolderCustomIcon(folderId);
	};

	const reorderFolderApps = (folderId: string, orderedKeys: string[]) => {
		updateDockLayout(reorderFolderItemsLayout(layoutRef.current, folderId, orderedKeys));
	};

	const addAppToFolder = async (app: AppInfo, folderId: string): Promise<boolean> => {
		if (!pinsRef.current || !layoutRef.current.folders.some((entry) => entry.id === folderId))
			return false;
		const existing = pinsRef.current.find((pin) => isSameApp(pin, app));
		if (existing) {
			const key = itemKey(existing);
			if (!canAddToFolder(folderId, [key])) return false;
			updateDockLayout(addAppsToFolderLayout(layoutRef.current, folderId, [key]));
			return true;
		}
		const pin = await resolvePinForApp(app);
		if (!canAddToFolder(folderId, [itemKey(pin)])) return false;
		insertPins([pin], { folderId });
		return true;
	};

	/** Drops a folder member below the panel onto the dock, returning it to the
	 * top level at the slot under the pointer. */
	const dropFolderAppOnDock = (
		folderId: string,
		appKey: string,
		clientX: number,
		clientY: number
	): boolean => {
		const dock = dockRef.current?.getBoundingClientRect();
		if (!dock) return false;
		const insideDock =
			clientX >= dock.left - 32 &&
			clientX <= dock.right + 32 &&
			clientY >= dock.top - 18 &&
			clientY <= dock.bottom + 18;
		if (!insideDock) return false;
		const centers = Array.from(
			document.querySelectorAll<HTMLElement>("[data-dock-pinned]")
		).map((element) => {
			const rect = element.getBoundingClientRect();
			return rect.left + rect.width / 2;
		});
		const index = insertionIndex(clientX, centers);
		updateDockLayout(removeAppFromFolderLayout(layoutRef.current, folderId, appKey, index));
		return true;
	};

	// A press outside the dock while a menu or the Add App popup is open. The
	// click itself goes to whatever is under it (the window region keeps the
	// dock out of the way), so the backend's mouse hook reports it instead.
	useEffect(() => {
		const unlisten = listen("dock-dismiss-menu", () => {
			setContextMenu(null);
			setActiveSubmenu(null);
			setShowAddPopup(false);
			setAddTargetFolderId(null);
			setShowTrayPopup(false);
			setOpenFolderId(null);
			setRenamingFolderId(null);
			setFolderDropTarget(null);
		});
		return () => {
			unlisten.then((f) => f());
		};
	}, []);

	// The tallest the expanded bar has been, which sets the region's bottom band.
	const dockBandHeightRef = useRef(0);
	const sendDockRegion = useMemo(
		() =>
			createRegionSender((rects) => {
				invoke("set_window_region", { rects, scale: window.devicePixelRatio }).catch(() => {});
			}),
		[]
	);

	// Clip the dock window to what it draws (see window_region.rs). The bar
	// gets a full-width band along the bottom, as tall as the expanded bar plus
	// room for the icons' lift and tooltips above it, so its reveal and width
	// animations are never clipped; the click-through switching still keeps
	// the band clear unless the cursor is at the dock. The floating parts are
	// measured, padded for their shadows. While an icon is dragged the whole
	// window is included so the dragged icon isn't clipped.
	useEffect(() => {
		const bar = dockRef.current?.getBoundingClientRect();
		if (bar && isExpanded && !isHidden && isVisible) {
			dockBandHeightRef.current = Math.max(dockBandHeightRef.current, bar.height);
		}
		const band = (dockBandHeightRef.current || 72 * scale) + 64 * scale;
		const wanted: RegionRect[] = [
			{ x: 0, y: window.innerHeight - band, width: window.innerWidth, height: band }
		];
		if (isDragging) {
			wanted.push({ x: 0, y: 0, width: window.innerWidth, height: window.innerHeight });
		}
		wanted.push(
			...measureElements([
				[".preview-tooltip", 40],
				[".context-menu", 34],
				[".submenu", 34],
				[".dock-toast", 20],
				[".tray-icon-tooltip", 8],
				[".folder-panel", 44]
			])
		);
		// The Add App popup grows from scaleY 0, and that animation doesn't
		// re-render the dock, so its own box would be measured collapsed. Its
		// anchor isn't transformed and is exactly as tall as the open popup, so
		// the height comes from there and the width from the popup itself.
		for (const popup of [
			popupRef.current,
			showTrayPopup ? trayPopupRef.current : null,
			folderOpen ? folderPanelRef.current : null
		]) {
			const anchor = popup?.parentElement;
			if (popup && anchor) {
				const a = anchor.getBoundingClientRect();
				if (popup === folderPanelRef.current) {
					// The folder panel scales from its anchor; the anchor is the
					// untransformed box and also spans the pointing arrow.
					wanted.push(
						padRect({ x: a.left, y: a.top, width: a.width, height: a.height + 8 }, 40)
					);
					continue;
				}
				const p = popup.getBoundingClientRect();
				wanted.push(padRect({ x: p.left, y: a.top, width: p.width, height: a.height }, 40));
			}
		}
		sendDockRegion(wanted);
	});

	// Reports the native menu/popup hit rectangle. The Add App popup grows from
	// scaleY 0, so its own transformed box is too short; use the untransformed
	// anchor for the vertical bounds. Everything stays in CSS pixels and Rust
	// applies the webview DPR (#418), covering text scaling and fractional
	// displays.
	const reportMenuRect = useCallback(() => {
		let open = false;
		let rect = null;

		if (contextMenu && menuRef.current) {
			const submenu = activeSubmenu
				? menuRef.current.querySelector(`.submenu[data-submenu="${activeSubmenu}"]`)
				: null;
			rect = menuInputRect(
				menuRef.current.getBoundingClientRect(),
				submenu?.getBoundingClientRect() ?? null
			);
			// An app menu opened from an open folder keeps the folder panel
			// interactive too, so both its area and the menu stay clickable.
			const folderAnchor = folderOpen ? folderPanelRef.current?.parentElement : null;
			if (folderAnchor) {
				const a = folderAnchor.getBoundingClientRect();
				const right = Math.max(rect.x + rect.width, a.right);
				const bottom = Math.max(rect.y + rect.height, a.bottom + 8);
				const left = Math.min(rect.x, a.left);
				const top = Math.min(rect.y, a.top);
				rect = {
					x: Math.round(left),
					y: Math.round(top),
					width: Math.round(right - left),
					height: Math.round(bottom - top)
				};
			}
			open = true;
		} else if (showAddPopup || showTrayPopup || folderOpen) {
			if (folderOpen && !showAddPopup && !showTrayPopup) {
				const anchor = folderPanelRef.current?.parentElement;
				if (anchor) {
					const a = anchor.getBoundingClientRect();
					rect = {
						x: Math.round(a.left),
						y: Math.round(a.top),
						width: Math.round(a.width),
						height: Math.round(a.height + 8)
					};
					open = true;
				}
			} else {
				const popup = showTrayPopup ? trayPopupRef.current : popupRef.current;
				const anchor = popup?.parentElement;
				if (popup && anchor) {
					rect = popupInputRect(
						popup.getBoundingClientRect(),
						anchor.getBoundingClientRect()
					);
					open = true;
				}
			}
		}

		invoke("set_menu_open", { open, rect, scale: window.devicePixelRatio }).catch(() => {});
	}, [
		contextMenu,
		popupOpen,
		showAddPopup,
		showTrayPopup,
		folderOpen,
		folderAnchorX,
		activeSubmenu
	]);

	useEffect(() => {
		reportMenuRect();
	}, [
		reportMenuRect,
		pinnedApps,
		activeApps,
		trayApps,
		trayPopupLayout,
		popupBottom,
		viewportWidth,
		viewportHeight,
		menuPos,
		scale,
		dockLayout,
		openFolderId,
		folderAnchorX
	]);

	// The dock is WS_EX_NOACTIVATE so it never steals focus from the user's
	// app. Add App needs a text field and the hidden-tray popup needs Escape, so
	// temporarily make the dock activatable while either is open, then restore
	// no-activate and the window that had focus. The refocus after activation
	// matters: the element already has DOM focus, but Windows only delivers
	// keys once the window is foreground. The request counter is shared by both
	// popups so opening one cancels the other's pending hand-back.
	const popupFocusRequest = useRef(0);
	useEffect(() => {
		if (!showAddPopup) return;
		const request = ++popupFocusRequest.current;
		invoke("set_dock_keyboard_focus", { active: true })
			.then(() => {
				if (popupFocusRequest.current === request) {
					popupRef.current
						?.querySelector<HTMLInputElement>(".popup-search-input")
						?.focus();
				}
			})
			.catch(() => {});
		return () => {
			// StrictMode mounts effects twice; defer deactivation so a second
			// mount cancels it before it hands focus back.
			setTimeout(() => {
				if (popupFocusRequest.current === request) {
					invoke("set_dock_keyboard_focus", { active: false }).catch(() => {});
				}
			}, 0);
		};
	}, [showAddPopup]);

	useEffect(() => {
		// Opening a folder by click or keyboard makes the dock activatable so
		// Escape, the rename field and arrow navigation work. Hover-opening
		// during an OS file drag must not steal foreground from the drag source,
		// unless a rename is started from that panel.
		if (!openFolderId) return;
		const shouldActivate =
			!folderOpenedByDragRef.current ||
			renamingFolderId === openFolderId ||
			folderFocusActivatedRef.current;
		if (!shouldActivate) return;
		folderFocusActivatedRef.current = true;
		const request = ++popupFocusRequest.current;
		const focusInput = renamingFolderId === openFolderId;
		invoke("set_dock_keyboard_focus", { active: true })
			.then(() => {
				if (popupFocusRequest.current !== request) return;
				const input = focusInput
					? folderPanelRef.current?.querySelector<HTMLInputElement>(
							".folder-rename-input"
						)
					: null;
				(input ?? folderPanelRef.current)?.focus();
			})
			.catch(() => {});
		return () => {
			setTimeout(() => {
				if (popupFocusRequest.current === request) {
					invoke("set_dock_keyboard_focus", { active: false }).catch(() => {});
				}
			}, 0);
		};
	}, [openFolderId, renamingFolderId]);

	useEffect(() => {
		if (!openFolderId) return;
		const onKeyDown = (event: KeyboardEvent) => {
			if (event.key !== "Escape") return;
			event.preventDefault();
			if (renamingFolderId) {
				setRenamingFolderId(null);
				folderPanelRef.current?.focus();
			} else {
				closeFolder();
			}
		};
		window.addEventListener("keydown", onKeyDown);
		return () => window.removeEventListener("keydown", onKeyDown);
	}, [openFolderId, renamingFolderId]);

	const dockItems = useMemo(() => {
		const runningMap = new Map();
		activeApps.forEach((a) => {
			const id = appIdentity(a.path, a.executable, a.name);
			if (!runningMap.has(id)) runningMap.set(id, a);
		});

		const matchedRunningKeys = new Set<string>();

		const findRunningApp = (p: AppInfo) => {
			// 1. Try exact match by identity
			const id = appIdentity(p.path, p.executable, p.name);
			let running = runningMap.get(id);
			if (running) {
				matchedRunningKeys.add(appIdentity(running.path, running.executable, running.name));
				return running;
			}

			// 2. Try match by path (without executable)
			const pathId = appIdentity(p.path);
			running = runningMap.get(pathId);
			if (running) {
				matchedRunningKeys.add(appIdentity(running.path, running.executable, running.name));
				return running;
			}

			// A web app pinned by its id is running only as a window with its name.
			if (isWebAppId(p.path)) {
				const found = activeApps.find(
					(a) => !matchedRunningKeys.has(itemKey(a)) && isSameWebApp(p, a)
				);
				if (found) matchedRunningKeys.add(itemKey(found));
				return found;
			}

			// 3. Try fallback match by executable name if defined
			if (p.executable) {
				const targetExe = p.executable.toLowerCase();
				const found = activeApps.find(
					(a) =>
						!isIdentifier(a.path) &&
						a.executable?.toLowerCase() === targetExe &&
						canMatchByProgram(p, a)
				);
				if (found) {
					matchedRunningKeys.add(appIdentity(found.path, found.executable, found.name));
					return found;
				}
			}

			// 4. Try fallback match by path's file name (e.g., if path is "msedge" and running app's executable is "msedge.exe")
			const pinFilename = p.path.split("/").pop()?.split("\\").pop()?.toLowerCase() || "";
			if (pinFilename) {
				const found = activeApps.find((a) => {
					if (isIdentifier(a.path) || !canMatchByProgram(p, a)) return false;
					const runExe =
						a.executable?.toLowerCase() ||
						a.path.split("/").pop()?.split("\\").pop()?.toLowerCase() ||
						"";
					return (
						runExe === pinFilename ||
						runExe === `${pinFilename}.exe` ||
						`${runExe}.exe` === pinFilename
					);
				});
				if (found) {
					matchedRunningKeys.add(appIdentity(found.path, found.executable, found.name));
					return found;
				}
			}

			// A pinned shell id and a visible window can have different paths
			// (for example com.sehaz.bloom and bloom.exe). Match both visible
			// and background apps so the window cannot become a second dock item.
			const equivalent = activeApps.find(
				(app) => !matchedRunningKeys.has(itemKey(app)) && isSameApp(p, app)
			);
			if (equivalent) {
				matchedRunningKeys.add(itemKey(equivalent));
				return equivalent;
			}
			return undefined;
		};

		const pinned: AppInfo[] = [
			{
				name: "Start",
				path: "start",
				icon: null,
				is_running: false,
				is_pinned: true,
				hwnd: undefined,
				all_hwnds: undefined,
				executable: undefined
			},
			...pinnedApps.map((p) => {
				const running = findRunningApp(p);
				// A web app keeps its own icon: its window's identity is the
				// browser's, which would mix the two up.
				const liveIcon = running && !isWebAppId(p.path) ? running : undefined;
				return {
					...p,
					is_running: !!running,
					icon_path: liveIcon?.path,
					icon_name: liveIcon?.name,
					hwnd: running?.hwnd,
					all_hwnds: running?.all_hwnds,
					tray_ids: running?.tray_ids,
					is_background: running?.is_background
				};
			})
		];

		const hiddenBackground = new Set(hiddenBackgroundPaths);
		const unpinned = activeOrder
			.map((id) => activeApps.find((a) => appIdentity(a.path, a.executable, a.name) === id))
			.filter(
				(a): a is AppInfo =>
					!!a &&
					(dockShowBackgroundApps || !a.is_background) &&
					!matchedRunningKeys.has(itemKey(a)) &&
					!(
						a.is_background &&
						!a.is_pinned &&
						(dockShowHiddenIcons || hiddenBackground.has(a.path.toLowerCase()))
					)
			);

		return [...pinned, ...unpinned];
	}, [
		pinnedApps,
		activeApps,
		activeOrder,
		dockShowBackgroundApps,
		dockShowHiddenIcons,
		hiddenBackgroundPaths
	]);

	const startItem = useMemo(
		() => dockItems.find((i) => i.path === "start") as AppInfo,
		[dockItems]
	);
	const hiddenTrayApps = useMemo(
		() => selectHiddenTrayApps(trayApps, dockItems),
		[trayApps, dockItems]
	);
	const trayIconCount = hiddenTrayApps.reduce((count, app) => count + app.tray_ids.length, 0);
	const desiredTrayColumns = Math.min(4, Math.max(1, trayIconCount));
	const desiredTrayPopupWidth = Math.min(
		trayIconCount ? desiredTrayColumns * 48 + 16 : 208,
		Math.max(1, viewportWidth / scale - 32)
	);
	const trayPopupWidth = trayPopupLayout.width || desiredTrayPopupWidth;
	const trayColumns = Math.max(
		1,
		Math.min(desiredTrayColumns, Math.floor((trayPopupWidth - 16 + 4) / 48))
	);

	useLayoutEffect(() => {
		if (!showTrayPopup) return;
		const position = () => {
			const button = trayButtonRef.current?.getBoundingClientRect();
			const dock = dockRef.current?.getBoundingClientRect();
			if (!button || !dock) return;
			// The card tucks behind the pill. Keep its bottom corners inside the
			// dock's rounded shoulders, even when the dock is narrower than the
			// popup would like to be.
			const inset = 12;
			const dockLeft = dock.left / scale;
			const dockRight = dock.right / scale;
			const width = Math.min(desiredTrayPopupWidth, Math.max(1, dockRight - dockLeft - inset * 2));
			const left = Math.min(
				Math.max(button.right / scale - width, dockLeft + inset),
				dockRight - inset - width
			);
			setTrayPopupLayout((prev) =>
				Math.abs(prev.left - left) < 0.5 && Math.abs(prev.width - width) < 0.5
					? prev
					: { left, width }
			);
		};
		position();
		const observer = new ResizeObserver(position);
		if (dockRef.current) observer.observe(dockRef.current);
		return () => observer.disconnect();
	}, [
		showTrayPopup,
		scale,
		viewportWidth,
		desiredTrayPopupWidth,
		dockItems,
		dockExtras,
		isAdaptive
	]);

	useEffect(() => {
		if (!dockShowHiddenIcons || !isVisible || isDragging || contextMenu || showAddPopup) {
			setShowTrayPopup(false);
		}
	}, [dockShowHiddenIcons, isVisible, isDragging, contextMenu, showAddPopup]);

	useEffect(() => {
		if (!showTrayPopup) return;
		for (const app of hiddenTrayApps) void fetchIcon(app.path, app.name);
	}, [showTrayPopup, hiddenTrayApps]);

	useEffect(() => {
		if (!showTrayPopup) {
			setTrayTooltip(null);
			return;
		}
		// Like Add App, the dock must temporarily become activatable or Windows
		// keeps sending keys to the foreground app and Escape never arrives.
		// The shared request counter keeps opening one popup while the other's
		// cleanup is pending from handing focus back.
		const request = ++popupFocusRequest.current;
		trayPopupRef.current?.focus();
		invoke("set_dock_keyboard_focus", { active: true })
			.then(() => {
				if (popupFocusRequest.current === request) trayPopupRef.current?.focus();
			})
			.catch(() => {});
		const keydown = (event: KeyboardEvent) => {
			if (event.key !== "Escape") return;
			event.preventDefault();
			closePopup();
			trayButtonRef.current?.focus();
		};
		const mousedown = (event: MouseEvent) => {
			if (
				!trayPopupRef.current?.contains(event.target as Node) &&
				!trayButtonRef.current?.contains(event.target as Node)
			)
				closePopup();
		};
		const blur = () => closePopup();
		window.addEventListener("keydown", keydown);
		window.addEventListener("blur", blur);
		document.addEventListener("mousedown", mousedown, true);
		return () => {
			window.removeEventListener("keydown", keydown);
			window.removeEventListener("blur", blur);
			document.removeEventListener("mousedown", mousedown, true);
			// StrictMode mounts effects twice; defer deactivation so a second
			// mount cancels it before it hands focus back.
			setTimeout(() => {
				if (popupFocusRequest.current === request) {
					invoke("set_dock_keyboard_focus", { active: false }).catch(() => {});
				}
			}, 0);
		};
	}, [showTrayPopup]);
	// Only a deliberate icon hover dismisses Start. Once dismissed, the session
	// belongs to the whole dock, including the gaps between icons and its popups.
	const dockPopupRequested = !!contextMenu || popupOpen || nativeMenuOpen;
	const dockHoverTarget =
		hoveredApp !== null && (!startItem || hoveredApp !== itemKey(startItem)) ? hoveredApp : null;
	const keepShellInteraction =
		shellInteraction && (isDockHovered || !!previewData || dockPopupRequested);
	useEffect(() => {
		const report = (active: boolean) => {
			void invoke("set_dock_popup_active", { active }).catch(console.error);
		};
		if (dockPopupRequested || keepShellInteraction) {
			report(true);
			return;
		}
		// Cancel short pass-overs; restarting for a different icon requires a
		// fresh dwell. A brief leave grace bridges the dock-to-popup handoff.
		const timer = setTimeout(() => report(dockHoverTarget !== null), dockHoverTarget ? 350 : 250);
		return () => clearTimeout(timer);
	}, [dockPopupRequested, dockHoverTarget, keepShellInteraction]);
	useEffect(() => {
		let disposed = false;
		const unlisten = listen<boolean>("dock-shell-interaction", ({ payload }) => {
			if (!disposed) setShellInteraction(payload);
		});
		return () => {
			disposed = true;
			void unlisten.then((stop) => stop());
			void invoke("set_dock_popup_active", { active: false });
		};
	}, []);
	const pinnedItems = useMemo(
		() => dockItems.filter((i) => i.path !== "start" && i.is_pinned),
		[dockItems]
	);
	const unpinnedItems = useMemo(() => dockItems.filter((i) => !i.is_pinned), [dockItems]);
	const pinnedByKey = useMemo(
		() => new Map(pinnedItems.map((app) => [itemKey(app), app])),
		[pinnedItems]
	);

	const topItems = useMemo<TopEntry[]>(() => {
		const entries: TopEntry[] = [];
		for (const token of dockLayout.top) {
			if (token.kind === "app") {
				const app = pinnedByKey.get(token.key);
				if (app) {
					entries.push({
						kind: "app",
						tokenId: topTokenId(token),
						key: token.key,
						app
					});
				}
				continue;
			}
			const folder = dockLayout.folders.find((entry) => entry.id === token.id);
			if (!folder) continue;
			const apps = folder.items
				.map((key) => {
					const app = pinnedByKey.get(key);
					return app ? { app, key } : null;
				})
				.filter((entry): entry is { app: AppInfo; key: string } => !!entry);
			let runningCount = 0;
			let runningVisible = false;
			for (const { app } of apps) {
				if (!app.is_running) continue;
				runningCount += Math.max(app.all_hwnds?.length ?? 1, 1);
				if (!app.is_background) runningVisible = true;
			}
			entries.push({
				kind: "folder",
				tokenId: topTokenId(token),
				folder,
				apps,
				runningCount,
				runningBackground: runningCount > 0 && !runningVisible
			});
		}
		return entries;
	}, [dockLayout, pinnedByKey]);

	const runningDragRef = useRef(false);
	const folderAtPoint = (x: number, y: number, selector = "[data-dock-folder-drop]") => {
		const elements = Array.from(document.querySelectorAll<HTMLElement>(selector));
		for (const element of elements) {
			const rect = element.getBoundingClientRect();
			if (
				x >= rect.left - 5 &&
				x <= rect.right + 5 &&
				y >= rect.top - 5 &&
				y <= rect.bottom + 5
			) {
				return element.dataset.dockFolderDrop ?? element.dataset.dockFolderId ?? null;
			}
		}
		return null;
	};
	/** The pinned app whose icon is under the pointer, ignoring the one being
	 * dragged. Icons don't move while dragging now, so this is a real hover. */
	const pinnedAppAtPoint = (x: number, y: number, excludeKey: string) => {
		const wrappers = Array.from(
			document.querySelectorAll<HTMLElement>("[data-dock-pinned][data-dock-key]")
		);
		let best: { key: string; distance: number } | null = null;
		for (const element of wrappers) {
			const key = element.dataset.dockKey;
			if (!key || key === excludeKey) continue;
			const rect = element.getBoundingClientRect();
			const centerY = rect.top + rect.height / 2;
			if (
				x < rect.left - 3 ||
				x > rect.right + 3 ||
				Math.abs(y - centerY) > 42
			) {
				continue;
			}
			const distance = Math.abs(x - (rect.left + rect.width / 2));
			if (!best || distance < best.distance) best = { key, distance };
		}
		return best?.key ?? null;
	};

	/** After hovering another app for a moment, turn it into the folder target.
	 * A quick release over the same icon just reorders. */
	const updateMergeCandidate = (targetKey: string | null, draggedAppKey: string) => {
		if (!targetKey || targetKey === draggedAppKey) {
			clearMergeHover();
			return;
		}
		if (mergeCandidateRef.current === targetKey) return;
		mergeCandidateRef.current = targetKey;
		if (mergeHoverTimerRef.current) {
			clearTimeout(mergeHoverTimerRef.current);
			mergeHoverTimerRef.current = null;
		}
		setMergeTarget(null);
		mergeHoverTimerRef.current = setTimeout(() => {
			mergeHoverTimerRef.current = null;
			const active = draggingTopRef.current;
			if (
				mergeCandidateRef.current === targetKey &&
				active?.kind === "app" &&
				active.appKey === draggedAppKey
			) {
				setMergeTarget(targetKey);
			}
		}, MERGE_HOVER_DELAY_MS);
	};

	/** The top-level slot a running app dragged to `x` (CSS pixels) would be
	 * pinned at, or null while it's still outside the pinned icons. */
	const runningDropIndex = (x: number) => {
		const pinned = Array.from(document.querySelectorAll<HTMLElement>("[data-dock-pinned]"));
		const last = pinned[pinned.length - 1]?.getBoundingClientRect();
		if (!last || x > last.right + 8) return null;
		return insertionIndex(
			x,
			pinned.map((element) => {
				const rect = element.getBoundingClientRect();
				return rect.left + rect.width / 2;
			})
		);
	};

	// Drags from other apps (see dockDrop.ts). A file held over a running
	// app's icon brings its window forward; dropped on an icon it opens with
	// that app. Apps (from Start, or program and shortcut files) are pinned
	// where they're dropped, or into a folder when dropped on one.
	const [dropTargetKey, setDropTargetKey] = useState<string | null>(null);
	const [pinInsertIndex, setPinInsertIndex] = useState<number | null>(null);
	const externalDragRef = useRef<{
		items: DraggedItem[];
		pinning: boolean;
		hoverKey: string | null;
		folderHover: string | null;
		raiseTimer: ReturnType<typeof setTimeout> | null;
	} | null>(null);
	const dropStateRef = useRef({
		dockItems,
		insertPins,
		showActionError,
		openFolderPanel
	});
	dropStateRef.current = { dockItems, insertPins, showActionError, openFolderPanel };

	useEffect(() => {
		invoke("setup_dock_drop").catch(() => {});
		return () => {
			if (mergeHoverTimerRef.current) clearTimeout(mergeHoverTimerRef.current);
			for (const timer of folderMorphTimersRef.current.values()) clearTimeout(timer);
			folderMorphTimersRef.current.clear();
		};
	}, []);

	useEffect(() => {
		const pinnedCenters = () =>
			Array.from(document.querySelectorAll<HTMLElement>("[data-dock-pinned]")).map((element) => {
				const rect = element.getBoundingClientRect();
				return rect.left + rect.width / 2;
			});
		const keyAt = (x: number, y: number) =>
			document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-dock-key]")?.dataset.dockKey ??
			null;
		const folderAt = (x: number, y: number) =>
			document
				.elementFromPoint(x, y)
				?.closest<HTMLElement>("[data-dock-folder-drop]")?.dataset.dockFolderDrop ?? null;
		const appFor = (key: string | null) =>
			key ? dropStateRef.current.dockItems.find((app) => itemKey(app) === key) : undefined;
		const stopRaise = () => {
			const drag = externalDragRef.current;
			if (drag?.raiseTimer) clearTimeout(drag.raiseTimer);
			if (drag) drag.raiseTimer = null;
		};
		const stopFolderHover = () => {
			if (folderHoverTimerRef.current) {
				clearTimeout(folderHoverTimerRef.current);
				folderHoverTimerRef.current = null;
			}
		};
		const finish = () => {
			stopRaise();
			stopFolderHover();
			externalDragRef.current = null;
			setDropTargetKey(null);
			setPinInsertIndex(null);
			setFolderDropTarget(null);
			if (folderOpenedByDragRef.current) {
				folderOpenedByDragRef.current = false;
				setOpenFolderId(null);
				setRenamingFolderId(null);
			}
		};
		/** Updates the drag's target for a point in physical window pixels and
		 * returns it in CSS pixels. */
		const track = (event: DockDragEvent) => {
			const drag = externalDragRef.current;
			if (!drag || event.x === undefined || event.y === undefined) return null;
			const x = event.x / window.devicePixelRatio;
			const y = event.y / window.devicePixelRatio;
			const folderHit = folderAt(x, y);
			if (drag.pinning) {
				setFolderDropTarget(folderHit);
				setPinInsertIndex(folderHit ? null : insertionIndex(x, pinnedCenters()));
				return { x, y };
			}
			const key = keyAt(x, y);
			setDropTargetKey(key);
			setFolderDropTarget(folderHit);
			if (key !== drag.hoverKey) {
				drag.hoverKey = key;
				stopRaise();
				const app = appFor(key);
				const hwnd = app?.all_hwnds?.[0]?.[0] ?? app?.hwnd;
				if (hwnd) {
					drag.raiseTimer = setTimeout(() => {
						invoke("raise_window_for_drag", { hwnd }).catch(() => {});
					}, DRAG_RAISE_DELAY_MS);
				}
			}
			if (folderHit && !key) {
				if (drag.folderHover !== folderHit) {
					drag.folderHover = folderHit;
					stopFolderHover();
					if (openFolderIdRef.current !== folderHit) {
						folderHoverTimerRef.current = setTimeout(() => {
							folderHoverTimerRef.current = null;
							folderOpenedByDragRef.current = true;
							dropStateRef.current.openFolderPanel(folderHit, { fromDrag: true });
						}, 380);
					}
				}
			} else {
				drag.folderHover = null;
				stopFolderHover();
			}
			return { x, y };
		};
		const drop = async (event: DockDragEvent) => {
			const drag = externalDragRef.current;
			const point = track(event);
			const items = event.items?.length ? event.items : (drag?.items ?? []);
			const { insertPins: pin, showActionError: fail } = dropStateRef.current;
			const folderTarget = point ? folderAt(point.x, point.y) ?? folderDropTargetRef.current : null;
			const appKey = point ? keyAt(point.x, point.y) : null;
			const topIndex = point ? insertionIndex(point.x, pinnedCenters()) : 0;
			finish();
			if (!drag || !point) return;
			if (drag.pinning) {
				const pins = await invoke<AppInfo[]>("dock_pins_for_dropped", { items }).catch(
					() => null
				);
				if (!pins) fail(null);
				else if (pins.length) {
					if (folderTarget) pin(pins, { folderId: folderTarget });
					else pin(pins, { topIndex });
				}
				return;
			}
			const app = appFor(appKey);
			const files = droppedFiles(items);
			if (!app || !files.length) return;
			invoke("open_files_with_app", { appPath: app.path, files }).catch(() => fail(null));
		};
		const unlisten = listen<DockDragEvent>("dock-drag", ({ payload }) => {
			if (payload.kind === "enter") {
				stopRaise();
				stopFolderHover();
				const items = payload.items ?? [];
				externalDragRef.current = {
					items,
					pinning: isPinningDrag(items),
					hoverKey: null,
					folderHover: null,
					raiseTimer: null
				};
				track(payload);
			} else if (payload.kind === "over") {
				track(payload);
			} else if (payload.kind === "leave") {
				finish();
			} else {
				void drop(payload);
			}
		});
		return () => {
			stopRaise();
			if (folderHoverTimerRef.current) clearTimeout(folderHoverTimerRef.current);
			void unlisten.then((stop) => stop());
		};
	}, []);

	// Latest state for the Win+Number listener, which subscribes only once.
	useEffect(() => {
		topItemsRef.current = topItems;
		handleAppClickRef.current = handleAppClick;
		handleFolderActivateRef.current = toggleFolderPanel;
		openFolderIdRef.current = openFolderId;
	});

	useEffect(() => {
		// The backend claims Win+1-9 while the native taskbar is hidden and reports
		// which pinned slot was pressed; behaviour matches a click on that icon.
		const unlisten = listen<number>("dock-win-number", (event) => {
			const item = topItemsRef.current[event.payload];
			if (!item) return;
			if (item.kind === "folder") handleFolderActivateRef.current(item.folder.id);
			else handleAppClickRef.current(item.app);
		});
		return () => {
			unlisten.then((f) => f());
		};
	}, []);

	// Top-level items are dragged with a floating ghost while their slot
	// becomes an empty gap in the row, so the landing spot is always visible.
	// Hovering another app turns it into a folder target instead of moving the gap.
	const updateDragGap = (index: number) => {
		dragGapIndexRef.current = index;
		setDragGapIndex((prev) => (prev === index ? prev : index));
	};

	const updateTopDragTargets = (x: number, y: number, dragged: DraggedTop) => {
		if (dragged.kind === "app") {
			const folderHit = folderAtPoint(x, y, "[data-dock-folder-id]");
			if (folderHit) {
				clearMergeHover();
				setFolderDropTarget(folderHit);
				return;
			}
			if (folderDropTargetRef.current) setFolderDropTarget(null);
			const appHit = pinnedAppAtPoint(x, y, dragged.appKey);
			if (appHit) {
				updateMergeCandidate(appHit, dragged.appKey);
				return;
			}
			clearMergeHover();
		} else {
			if (folderDropTargetRef.current) setFolderDropTarget(null);
			clearMergeHover();
		}
		updateDragGap(insertionIndex(x, dragRemainingCentersRef.current));
	};

	const finishTopDrag = (clientX: number) => {
		const dragged = draggingTopRef.current;
		const mergeTarget = mergeTargetRef.current;
		const folderDropId = folderDropTargetRef.current;
		const insertIndex = dragged
			? insertionIndex(clientX, dragRemainingCentersRef.current)
			: null;
		clearMergeHover();
		setFolderDropTarget(null);
		setPinInsertIndex(null);
		dragGapIndexRef.current = null;
		setDragGapIndex(null);
		dragRemainingCentersRef.current = [];
		draggingTopRef.current = null;
		setDraggingTopToken(null);
		setIsDragging(false);
		setPressedApp(null);
		const mergeIntoFolder =
			dragged?.kind === "app" &&
			!folderDropId &&
			mergeTarget &&
			mergeTarget !== dragged.appKey &&
			layoutRef.current.top.some(
				(token) => token.kind === "app" && token.key === mergeTarget
			) &&
			layoutRef.current.top.some(
				(token) => token.kind === "app" && token.key === dragged.appKey
			);
		if (dragged?.kind === "app" && folderDropId) {
			if (canAddToFolder(folderDropId, [dragged.appKey])) {
				updateDockLayout(
					moveAppToFolderLayout(layoutRef.current, dragged.appKey, folderDropId)
				);
			}
		} else if (mergeIntoFolder) {
			const id = newFolderId(layoutRef.current.folders.map((folder) => folder.id));
			const merged = mergeAppsIntoNewFolder(
				layoutRef.current,
				dragged.appKey,
				mergeTarget,
				{ id, name: t("dock.folders.newFolderName") }
			);
			updateDockLayout(merged);
			setContextMenu(null);
			setActiveSubmenu(null);
			openFolderPanel(id);
		} else if (dragged && insertIndex !== null) {
			const layout = layoutRef.current;
			const ids = layout.top.map(topTokenId).filter((id) => id !== dragged.tokenId);
			ids.splice(Math.max(0, Math.min(insertIndex, ids.length)), 0, dragged.tokenId);
			const reordered = reorderTopTokens(layout, ids);
			if (serializeDockLayout(reordered) !== serializeDockLayout(layout)) {
				updateDockLayout(reordered);
			} else if (pinsRef.current) {
				persistDockState(pinsRef.current, layout);
			}
		}
		reorderingPins.current = false;
		const refresh = refreshAfterReorder.current;
		refreshAfterReorder.current = null;
		refresh?.();
	};

	const startTopPointerDrag = (event: React.PointerEvent, dragged: DraggedTop) => {
		if (event.button !== 0 || dragSessionRef.current) return;
		const top = layoutRef.current.top;
		const exists =
			dragged.kind === "app"
				? top.some((token) => token.kind === "app" && token.key === dragged.appKey)
				: top.some((token) => token.kind === "folder" && token.id === dragged.folderId);
		if (!exists) return;
		const wrapper = event.currentTarget as HTMLElement;
		const rect = wrapper.getBoundingClientRect();
		const session = {
			pointerId: event.pointerId,
			startX: event.clientX,
			startY: event.clientY,
			grabX: event.clientX - rect.left,
			top: rect.top,
			moved: false,
			dragged
		};
		dragSessionRef.current = session;

		function cleanup() {
			window.removeEventListener("pointermove", onMove, true);
			window.removeEventListener("pointerup", onUp, true);
			window.removeEventListener("pointercancel", onUp, true);
			window.removeEventListener("blur", onBlur);
		}

		function onBlur() {
			cleanup();
			dragSessionRef.current = null;
			if (session.moved) finishTopDrag(session.startX);
		}

		function onMove(moveEvent: PointerEvent) {
			if (moveEvent.pointerId !== session.pointerId || !dragSessionRef.current) return;
			if (!session.moved) {
				if (
					Math.hypot(
						moveEvent.clientX - session.startX,
						moveEvent.clientY - session.startY
					) < 4
				) {
					return;
				}
				session.moved = true;
				try {
					document.documentElement.setPointerCapture(moveEvent.pointerId);
				} catch {
					/* pointer capture is best-effort */
				}
				const wrappers = Array.from(
					document.querySelectorAll<HTMLElement>("[data-dock-pinned]")
				);
				dragRemainingCentersRef.current = wrappers
					.filter((element) => element.dataset.dockToken !== dragged.tokenId)
					.map((element) => {
						const r = element.getBoundingClientRect();
						return r.left + r.width / 2;
					});
				const initialGap = insertionIndex(
					moveEvent.clientX,
					dragRemainingCentersRef.current
				);
				updateDragGap(initialGap);
				reorderingPins.current = true;
				draggingTopRef.current = dragged;
				topDragClickGuardRef.current = true;
				setDraggingTopToken(dragged.tokenId);
				setIsDragging(true);
				dismissPreview();
				setFolderDropTarget(null);
				setPinInsertIndex(null);
				clearMergeHover();
				dragGhostPosRef.current = {
					left: moveEvent.clientX - session.grabX,
					top: session.top
				};
			}
			dragGhostPosRef.current = {
				left: moveEvent.clientX - session.grabX,
				top: session.top
			};
			if (dragGhostRef.current) {
				dragGhostRef.current.style.transform = `translate3d(${dragGhostPosRef.current.left}px, ${dragGhostPosRef.current.top}px, 0)`;
			}
			updateTopDragTargets(moveEvent.clientX, moveEvent.clientY, dragged);
		}

		function onUp(upEvent: PointerEvent) {
			if (upEvent.pointerId !== session.pointerId) return;
			cleanup();
			dragSessionRef.current = null;
			if (!session.moved) return;
			const blockClick = (clickEvent: MouseEvent) => {
				clickEvent.stopPropagation();
				clickEvent.preventDefault();
			};
			window.addEventListener("click", blockClick, true);
			window.setTimeout(() => {
				window.removeEventListener("click", blockClick, true);
				topDragClickGuardRef.current = false;
			}, 70);
			finishTopDrag(upEvent.clientX);
		}

		window.addEventListener("pointermove", onMove, true);
		window.addEventListener("pointerup", onUp, true);
		window.addEventListener("pointercancel", onUp, true);
		window.addEventListener("blur", onBlur);
	};

	useEffect(() => {
		// Only report true dock-window hover, not the edge-hover from Rust,
		// to avoid a feedback loop that keeps the dock open.
		invoke("set_dock_hovered", { hovered: isDockHovered }).catch(() => {});
	}, [isDockHovered]);

	useEffect(() => {
		const handleBlur = () => {
			closeMenu();
			closePopup();
			dismissPreview();
		};
		window.addEventListener("blur", handleBlur);
		return () => window.removeEventListener("blur", handleBlur);
	}, [dismissPreview]);

	useEffect(() => {
		if (previewTimerRef.current) clearTimeout(previewTimerRef.current);
		isPreviewHoveredRef.current = false;
		hoveredAppRef.current = hoveredApp;

		if (!hoveredApp) {
			const timer = setTimeout(() => setPreviewData(null), 100);
			return () => clearTimeout(timer);
		}

		let cancelled = false;
		if (hoveredApp && !isDragging) {
			const app = dockItems.find((a) => itemKey(a) === hoveredApp);
			if (app && app.is_running && !app.is_background) {
				const hwndsToCapture = app.all_hwnds || (app.hwnd ? [[app.hwnd, app.name]] : []);
				setPreviewData((prev) => {
					if (prev?.id !== itemKey(app)) return null;
					const previews = prev.previews.filter((preview) =>
						hwndsToCapture.some(([hwnd]) => hwnd === preview.hwnd)
					);
					if (previews.length === prev.previews.length) return prev;
					return previews.length ? { ...prev, previews } : null;
				});

				previewTimerRef.current = setTimeout(async () => {
					try {
						const results = await Promise.all(
							hwndsToCapture.map(async ([hwnd, title]) => {
								try {
									const res = await invoke<[string, number] | null>("capture_window_thumbnail", {
										hwnd,
										maxWidth: 320,
										maxHeight: 200
									});
									if (res) {
										const [image, lastFocused] = res;
										return { hwnd, title, image, lastFocused };
									}
								} catch {}
								// No thumbnail (e.g. minimized before one was cached): keep the
								// window so it can still be picked, and render a placeholder.
								return { hwnd, title, image: null, lastFocused: 0 };
							})
						);

						// Stable sort: windows without a focus time keep the backend's order.
						const captured = results
							.sort((a, b) => b.lastFocused - a.lastFocused)
							.map(({ hwnd, title, image }) => ({ hwnd, title, image }));
						const hasPreview = captured.length > 1 || captured.some((p) => p.image !== null);

						const currentHovered = hoveredAppRef.current;
						if (cancelled) return;
						if (hasPreview && currentHovered === itemKey(app)) {
							setPreviewData({ id: itemKey(app), previews: captured });
						} else if (currentHovered === itemKey(app)) {
							setPreviewData(null);
						}
					} catch (e) {
						if (!cancelled) {
							console.error("Failed to capture thumbnails:", e);
							setPreviewData(null);
						}
					}
				}, 300);
			} else {
				setPreviewData(null);
			}
		}

		return () => {
			cancelled = true;
			if (previewTimerRef.current) clearTimeout(previewTimerRef.current);
		};
	}, [hoveredApp, isDragging, dockItems]);

	const iconVariants = {
		idle: { y: 0, scale: 1 },
		hover: { y: -5, scale: 1.1 },
		merge: { y: -7, scale: 1.15 },
		drag: { y: -10, scale: 1.1, opacity: 0.8 },
		tap: { scale: 0.95 }
	};

	const folderIconVariants = {
		idle: { y: 0, scale: 1, rotate: 0, opacity: 1 },
		hover: { y: -6, scale: 1.09, rotate: -1.5, opacity: 1 },
		open: { y: -4, scale: 1.07, rotate: 0, opacity: 1 },
		drop: { y: -8, scale: 1.17, rotate: 0, opacity: 1 },
		drag: { y: -9, scale: 1.1, rotate: -2, opacity: 0.86 },
		tap: { scale: 0.94 }
	};

	const renderExtra = (extra: DockExtra) => (
		<motion.div
			key={extra.id}
			layout
			initial={{ opacity: 0, scale: 0 }}
			animate={{ opacity: 1, scale: 1 }}
			exit={{ opacity: 0, scale: 0, transition: { duration: 0.12 } }}
			className="dock-icon-wrapper"
			onContextMenu={(e) => handleExtraContextMenu(e, extra)}
			onMouseEnter={() => setHoveredApp(extra.id)}
			onMouseLeave={() => {
				setHoveredApp(null);
				setPressedApp(null);
			}}
			onMouseDown={(e) => {
				if (e.button === 1) e.preventDefault();
			}}
			onClick={(e) => {
				e.stopPropagation();
				handleExtraClick(extra);
			}}
		>
			{hoveredApp === extra.id && <div className="tooltip">{extra.name}</div>}
			<motion.div
				className="dock-icon"
				variants={iconVariants}
				animate={pressedApp === extra.id ? "tap" : hoveredApp === extra.id ? "hover" : "idle"}
				onPointerDown={() => setPressedApp(extra.id)}
				onPointerUp={() => setPressedApp(null)}
				onPointerCancel={() => setPressedApp(null)}
			>
				{extra.icon ? (
					<img src={extra.icon} alt={extra.name} draggable={false} />
				) : (
					<div className="fallback-icon">{extra.name[0]}</div>
				)}
			</motion.div>
		</motion.div>
	);

	const openFolderEntry = openFolder
		? topItems.find(
				(entry): entry is Extract<TopEntry, { kind: "folder" }> =>
					entry.kind === "folder" && entry.folder.id === openFolder.id
			)
		: undefined;
	const openFolderApps = openFolderEntry?.apps ?? [];
	const openFolderPanelWidth = folderPanelWidth(openFolderApps.length);
	const folderPanelMargin = 12;
	const folderPanelLeft = Math.max(
		folderPanelMargin,
		Math.min(
			folderAnchorX - openFolderPanelWidth / 2,
			Math.max(folderPanelMargin, viewportWidth - openFolderPanelWidth - folderPanelMargin)
		)
	);
	const folderArrowX = Math.max(
		22,
		Math.min(folderAnchorX - folderPanelLeft, Math.max(22, openFolderPanelWidth - 22))
	);
	const visibleTopEntries = draggingTopToken
		? topItems.filter((entry) => entry.tokenId !== draggingTopToken)
		: topItems;
	const dragGapAt =
		draggingTopToken !== null && dragGapIndex !== null
			? Math.max(0, Math.min(dragGapIndex, visibleTopEntries.length))
			: null;
	const draggedTopEntry = draggingTopToken
		? topItems.find((entry) => entry.tokenId === draggingTopToken)
		: undefined;

	return (
		<div
			className={`dock-container ${isDragging ? "dragging" : ""}`}
			onClick={() => {
				closeMenu();
				if (openFolderId) closeFolder();
			}}
		>
			<div
				style={{
					width: "100%",
					height: "100%",
					display: "flex",
					justifyContent: "center",
					alignItems: "flex-end"
				}}
			>
				{/* Layout projection transforms do not trigger ResizeObserver. */}
				<motion.div
					ref={dockRef}
					layout
					onUpdate={() => updateDockRectRef.current()}
					onAnimationComplete={() => updateDockRectRef.current()}
					onLayoutAnimationComplete={() => updateDockRectRef.current()}
					className={`dock ${isExpanded && !isHidden ? "dock-expanded" : ""} ${isImpacted && !isExpanded && !isHidden ? "dock-impacted" : ""} ${dockIconOnly ? "dock-icon-only" : ""} ${isAdaptive ? "dock-adaptive" : ""}`}
					onMouseEnter={() => setIsDockHovered(true)}
					onMouseLeave={() => {
						setIsDockHovered(false);
						setHoveredApp(null);
						setPressedApp(null);
					}}
					initial={{
						y: -800,
						opacity: 1,
						width: 34,
						height: 34,
						borderTopLeftRadius: 17,
						borderTopRightRadius: 17,
						borderBottomLeftRadius: 17,
						borderBottomRightRadius: 17
					}}
					animate={{
						y: !isReady ? -800 : isVisible ? (isHidden ? 100 : 0) : 150,
						width:
							isExpanded && !isHidden && isVisible ? (isAdaptive ? adaptiveWidth : "auto") : 34,
						height: isExpanded && !isHidden && isVisible ? "auto" : 34,
						borderTopLeftRadius: (isImpacted || isExpanded) && !isHidden && isVisible ? 18 : 17,
						borderTopRightRadius: (isImpacted || isExpanded) && !isHidden && isVisible ? 18 : 17,
						borderBottomLeftRadius: (isImpacted || isExpanded) && !isHidden && isVisible ? 0 : 17,
						borderBottomRightRadius: (isImpacted || isExpanded) && !isHidden && isVisible ? 0 : 17,
						opacity: isVisible ? 1 : 0,
						scale: scale
					}}
					transition={{
						y: { type: "spring", stiffness: 400, damping: 35, mass: 0.8 },
						width: { type: "spring", stiffness: 250, damping: 22, mass: 0.8 },
						height: { type: "spring", stiffness: 250, damping: 22, mass: 0.8 },
						layout: isDragging ? { duration: 0 } : { type: "spring", stiffness: 300, damping: 25 },
						borderTopLeftRadius: { type: "spring", stiffness: 500, damping: 30 },
						borderTopRightRadius: { type: "spring", stiffness: 500, damping: 30 },
						borderBottomLeftRadius: { type: "spring", stiffness: 500, damping: 30 },
						borderBottomRightRadius: { type: "spring", stiffness: 500, damping: 30 },
						opacity: { type: "tween", duration: 0.2 },
						scale: { duration: 0 }
					}}
					style={{ originX: 0.5, originY: 1, minWidth: 34 }}
					onContextMenu={(e) => handleContextMenu(e, null)}
				>
					<EdgeSurface
						edge="bottom"
						flares={isExpanded && !isHidden}
						reflective={edgeShineEnabled}
						resolutionScale={scale}
					/>
					<AnimatePresence>
						{isExpanded && (
							<motion.div
								key="dock-content"
								initial={{ opacity: 0 }}
								animate={{ opacity: 1 }}
								exit={{ opacity: 0 }}
								transition={{ duration: 0.15 }}
								className="dock-reorder-container"
							>
								{startItem && (
									<motion.div
										initial={{ opacity: 0, scale: 0 }}
										animate={{ opacity: 1, scale: 1 }}
										transition={{
											opacity: { duration: 0.15, delay: 0.15 },
											scale: { type: "spring", stiffness: 400, damping: 25, delay: 0.15 }
										}}
										className="dock-icon-wrapper"
										onContextMenu={(e) => handleContextMenu(e, startItem)}
										onMouseEnter={() => setHoveredApp(itemKey(startItem))}
										onMouseLeave={() => {
											setHoveredApp(null);
											setPressedApp(null);
										}}
									>
										{(!dockPreviewEnabled ||
											(dockPreviewEnabled && hoveredApp === itemKey(startItem))) && (
											<div className="tooltip">{t("dock.tooltip.start")}</div>
										)}
										<motion.div
											className="dock-icon"
											variants={iconVariants}
											animate={
												pressedApp === itemKey(startItem)
													? "tap"
													: hoveredApp === itemKey(startItem)
														? "hover"
														: "idle"
											}
											onPointerDown={() => setPressedApp(itemKey(startItem))}
											onPointerUp={() => setPressedApp(null)}
											onPointerCancel={() => setPressedApp(null)}
											onClick={(e) => {
												e.stopPropagation();
												handleAppClick(startItem);
											}}
										>
											<img
												src={resolveStartIcon(startIcon)}
												alt={t("dock.tooltip.start")}
												className="bloom-icon-img"
												style={
													startIcon.startsWith("custom:") ? { borderRadius: "8px" } : undefined
												}
												draggable={false}
											/>
										</motion.div>
									</motion.div>
								)}

								{dockTaskView && (
									<motion.div
										key="task-view"
										initial={{ opacity: 0, scale: 0 }}
										animate={{ opacity: 1, scale: 1 }}
										exit={{ opacity: 0, scale: 0, transition: { duration: 0.12 } }}
										className="dock-icon-wrapper"
										onContextMenu={(e) => {
											e.stopPropagation();
											e.preventDefault();
											setContextMenu({ x: e.clientX, y: e.clientY, app: null, taskView: true });
										}}
										onMouseEnter={() => setHoveredApp("task-view")}
										onMouseLeave={() => {
											setHoveredApp(null);
											setPressedApp(null);
										}}
									>
										{(!dockPreviewEnabled || hoveredApp === "task-view") && (
											<div className="tooltip">{t("ui.dock.taskView")}</div>
										)}
										<motion.div
											className="dock-icon"
											variants={iconVariants}
											animate={
												pressedApp === "task-view"
													? "tap"
													: hoveredApp === "task-view"
														? "hover"
														: "idle"
											}
											onPointerDown={() => setPressedApp("task-view")}
											onPointerUp={() => setPressedApp(null)}
											onPointerCancel={() => setPressedApp(null)}
											onClick={(e) => {
												e.stopPropagation();
												openTaskView();
											}}
										>
											<TaskViewIcon />
										</motion.div>
									</motion.div>
								)}

								{dockExtrasPosition === "left" && dockExtras.length > 0 && (
									<>
										{dockExtras.map((extra) => renderExtra(extra))}
										<div
											className="dock-app-divider"
											role="separator"
											aria-orientation="vertical"
										/>
									</>
								)}

								<div className="dock-reorder-group">
									{visibleTopEntries.map((entry, pinIndex) => (
										<Fragment key={entry.tokenId}>
											{dragGapAt === pinIndex && (
												<motion.div
													layout
													className="dock-drag-gap"
												/>
											)}
											{entry.kind === "folder" ? (
											<motion.div
												layout
												key={entry.tokenId}
												style={{ position: "relative" }}
												onPointerDown={(event) =>
													startTopPointerDrag(event, {
														kind: "folder",
														folderId: entry.folder.id,
														tokenId: entry.tokenId
													})
												}
												onContextMenu={(e) =>
													handleFolderContextMenu(e, entry.folder.id)
												}
												onMouseDown={(e) => {
													if (e.button === 1) e.preventDefault();
												}}
												onClick={(e) => {
													e.stopPropagation();
													if (!isDragging && !topDragClickGuardRef.current) {
														toggleFolderPanel(entry.folder.id);
													}
												}}
											>
												{(() => {
													const folder = entry.folder;
													const hoverKey = `folder:${folder.id}`;
													const isOpen = openFolderId === folder.id;
													const dropHover = folderDropTarget === folder.id;
													const isDragged = draggingTopToken === entry.tokenId;
													const isMorphing = folderMorphingIds.includes(folder.id);
													const icons = entry.apps
														.map(({ app }) => resolveAppIcon(app))
														.filter((icon): icon is ResolvedIcon => !!icon);
													return (
														<motion.div
															className={`dock-icon-wrapper dock-folder-wrapper${dropTargetKey === hoverKey ? " dock-drop-target" : ""}${pinInsertIndex === pinIndex ? " dock-insert-before" : ""}${pinInsertIndex === topItems.length && pinIndex === topItems.length - 1 ? " dock-insert-after" : ""}${isOpen ? " dock-folder-open" : ""}${dropHover ? " dock-folder-drop-target" : ""}${isDragged ? " dock-item-dragging" : ""}`}
															data-dock-folder-id={folder.id}
															data-dock-folder-drop={folder.id}
															data-dock-token={entry.tokenId}
															data-dock-pinned=""
															initial={ITEM_INITIAL}
															animate={ITEM_ANIMATE}
															exit={ITEM_EXIT}
															transition={ITEM_ENTRY_TRANSITION}
															onMouseEnter={() => setHoveredApp(hoverKey)}
															onMouseLeave={() => {
																setHoveredApp(null);
																setPressedApp(null);
															}}
														>
															{(!dockPreviewEnabled || hoveredApp === hoverKey) && (
																<div className="tooltip">
																	{isOpen
																		? t("dock.folders.close")
																		: folderName(folder)}
																</div>
															)}
															<motion.div
																className="dock-icon dock-folder-icon"
																variants={folderIconVariants}
																animate={
																	pressedApp === hoverKey
																		? "tap"
																		: isDragged
																			? "drag"
																			: dropHover
																				? "drop"
																				: isOpen
																					? "open"
																					: hoveredApp === hoverKey && !isDragging
																						? "hover"
																						: "idle"
																}
																onPointerDown={() => setPressedApp(hoverKey)}
																onPointerUp={() => setPressedApp(null)}
																onPointerCancel={() => setPressedApp(null)}
															>
																{!isMorphing &&
																	(isOpen ? (
																		<motion.span
																			className="dock-folder-close-tile"
																			initial={{ opacity: 0, scale: 0.7 }}
																			animate={{ opacity: 1, scale: 1 }}
																			transition={{
																				type: "spring",
																				stiffness: 520,
																				damping: 26
																			}}
																			aria-hidden="true"
																		>
																			<ChevronDown
																				size={18}
																				strokeWidth={2.4}
																			/>
																		</motion.span>
																	) : (
																		<FolderIconArt
																			icons={icons}
																			customIcon={
																				customIcons[
																					folderIconKey(folder.id)
																				] ?? null
																			}
																		/>
																	))}
															</motion.div>
															{!isMorphing &&
																entry.runningCount > 0 && (
																	<WindowDots
																		count={entry.runningCount}
																		background={entry.runningBackground}
																	/>
																)}
														</motion.div>
													);
												})()}
											</motion.div>
										) : (
											<motion.div
												layout
												key={entry.tokenId}
												style={{ position: "relative" }}
												onPointerDown={(event) =>
													startTopPointerDrag(event, {
														kind: "app",
														appKey: entry.key,
														tokenId: entry.tokenId
													})
												}
												onContextMenu={(e) => handleContextMenu(e, entry.app)}
												onMouseDown={(e) => {
													if (e.button === 1) e.preventDefault();
												}}
												onAuxClick={(e) => handleMiddleClick(e, entry.app)}
												onClick={(e) => {
													e.stopPropagation();
													if (!isDragging && !topDragClickGuardRef.current) {
														handleAppClick(entry.app);
													}
												}}
											>
												{(() => {
													const app = entry.app;
													const isMergeTarget = mergeTargetKey === entry.key;
													const isDragged = draggingTopToken === entry.tokenId;
													return (
														<motion.div
															className={`dock-icon-wrapper${dropTargetKey === entry.key ? " dock-drop-target" : ""}${pinInsertIndex === pinIndex ? " dock-insert-before" : ""}${pinInsertIndex === topItems.length && pinIndex === topItems.length - 1 ? " dock-insert-after" : ""}${isMergeTarget ? " dock-merge-target" : ""}${isDragged ? " dock-item-dragging" : ""}`}
															data-dock-key={entry.key}
															data-dock-token={entry.tokenId}
															data-dock-pinned=""
															initial={ITEM_INITIAL}
															animate={ITEM_ANIMATE}
															exit={ITEM_EXIT}
															transition={ITEM_ENTRY_TRANSITION}
															onMouseEnter={() => setHoveredApp(entry.key)}
															onMouseLeave={() => {
																if (!isPreviewHoveredRef.current) {
																	setHoveredApp(null);
																	setPressedApp(null);
																}
															}}
														>
															<AnimatePresence>
																{dockPreviewEnabled &&
																	previewData &&
																	previewData.id === entry.key &&
																	hoveredApp === entry.key && (
																		<motion.div
																			className={`preview-tooltip ${previewData.previews.length > 1 ? "multi" : ""}`}
																			initial={{ opacity: 0, y: 10, scale: 0.95 }}
																			animate={{ opacity: 1, y: 0, scale: 1 }}
																			exit={{ opacity: 0, scale: 0.95 }}
																			transition={{ duration: 0.15 }}
																			onMouseEnter={() => {
																				isPreviewHoveredRef.current = true;
																			}}
																			onMouseLeave={() => {
																				isPreviewHoveredRef.current = false;
																				setHoveredApp(null);
																				setPressedApp(null);
																			}}
																		>
																			<div className="preview-items">
																				{previewData.previews.map((prev, idx) => (
																					<div
																						key={prev.hwnd}
																						className="preview-item"
																						onClick={(e) => handlePreviewActivate(e, prev.hwnd)}
																					>
																						{prev.image ? (
																							<img
																								src={prev.image}
																								alt={t("dock.preview.imageAlt", {
																									index: idx
																								})}
																							/>
																						) : (
																							<div
																								className="preview-placeholder"
																								aria-hidden="true"
																							>
																								<svg
																									width="28"
																									height="28"
																									viewBox="0 0 24 24"
																									fill="none"
																									stroke="currentColor"
																									strokeWidth="1.5"
																								>
																									<rect
																										x="3"
																										y="4"
																										width="18"
																										height="16"
																										rx="2"
																									></rect>
																									<line
																										x1="3"
																										y1="9"
																										x2="21"
																										y2="9"
																									></line>
																								</svg>
																							</div>
																						)}
																						<div className="preview-label" title={prev.title || app.name}>
																												{prev.title || app.name}
																										</div>
																						<button
																							className="preview-close-btn"
																							onClick={(e) =>
																								handleClosePreview(e, prev.hwnd)
																							}
																							title={t("dock.tooltip.closeWindow")}
																						>
																							<svg
																								width="10"
																								height="10"
																								viewBox="0 0 24 24"
																								fill="none"
																								stroke="currentColor"
																								strokeWidth="3"
																								strokeLinecap="round"
																							>
																								<line
																									x1="18"
																									y1="6"
																									x2="6"
																									y2="18"
																								></line>
																								<line
																									x1="6"
																									y1="6"
																									x2="18"
																									y2="18"
																								></line>
																							</svg>
																						</button>
																					</div>
																				))}
																			</div>
																		</motion.div>
																	)}
															</AnimatePresence>

															{/* Fallback to text tooltip if previews are disabled, app isn't running, or preview failed to load */}
															{!isMergeTarget &&
																(!dockPreviewEnabled ||
																	(dockPreviewEnabled &&
																		hoveredApp === entry.key &&
																		!previewData)) && (
																	<div className="tooltip">{app.name}</div>
																)}
															{isMergeTarget && (
																<div className="dock-merge-hint" aria-hidden="true">
																	<motion.div
																		className="dock-merge-hint-pill"
																		initial={{
																			opacity: 0,
																			y: 8,
																			scale: 0.88
																		}}
																		animate={{
																			opacity: 1,
																			y: 0,
																			scale: 1
																		}}
																		transition={{
																			type: "spring",
																			stiffness: 520,
																			damping: 28
																		}}
																	>
																		<FolderPlus
																			size={12}
																			strokeWidth={2.2}
																			aria-hidden="true"
																		/>
																		{t("dock.folders.mergeHint")}
																	</motion.div>
																</div>
															)}
															<motion.div
																className="dock-icon"
																variants={iconVariants}
																animate={
																	pressedApp === entry.key
																		? "tap"
																		: isDragged
																			? "drag"
																			: isMergeTarget
																				? "merge"
																				: isDragging && !app.is_pinned
																					? "idle"
																					: hoveredApp === entry.key && !isDragging
																						? "hover"
																						: "idle"
																}
																whileDrag="drag"
																onPointerDown={() => setPressedApp(entry.key)}
																onPointerUp={() => setPressedApp(null)}
																onPointerCancel={() => setPressedApp(null)}
															>
																{(() => {
																	const resolved = resolveAppIcon(app);
																	return resolved ? (
																		<img
																			src={resolved.src}
																			alt={app.name}
																			className={resolved.className ?? ""}
																			draggable={false}
																		/>
																	) : (
																		<div className="fallback-icon">
																			{app.name[0]}
																		</div>
																	);
																})()}
															</motion.div>
															{app.is_running &&
																(dockShowBackgroundApps || !app.is_background) && (
																	<WindowDots
																		count={app.all_hwnds?.length ?? 1}
																		background={app.is_background}
																	/>
																)}
														</motion.div>
													);
												})()}
											</motion.div>
											)}
										</Fragment>
									))}
									{dragGapAt === visibleTopEntries.length && (
										<motion.div layout className="dock-drag-gap" />
									)}
								</div>

								{dockSeparatorEnabled &&
									unpinnedItems.length > 0 &&
									(topItems.length > 0 || startItem) && (
										<div
											className="dock-app-divider"
											role="separator"
											aria-orientation="vertical"
										/>
									)}

								{unpinnedItems.map((app) => (
									<motion.div
										key={itemKey(app)}
										layout
										initial={{ opacity: 0, scale: 0 }}
										animate={{
											opacity: 1,
											scale: 1,
											transition: {
												opacity: { duration: 0.15, delay: 0.15 },
												scale: { type: "spring", stiffness: 400, damping: 25, delay: 0.15 }
											}
										}}
										exit={{ opacity: 0, scale: 0, transition: { duration: 0.12 } }}
										className={`dock-icon-wrapper${dropTargetKey === itemKey(app) ? " dock-drop-target" : ""}`}
										data-dock-key={itemKey(app)}
										// Dragging a running app into the pinned icons pins it there,
										// as on the taskbar (#463).
										drag={app.path === "start" ? false : "x"}
										dragSnapToOrigin
										dragMomentum={false}
										onDragStart={() => {
											runningDragRef.current = true;
											dismissPreview();
											setFolderDropTarget(null);
										}}
										onDrag={(_, info) => {
											const folderHit = folderAtPoint(
												info.point.x,
												info.point.y,
												"[data-dock-folder-id]"
											);
											setFolderDropTarget(folderHit);
											setPinInsertIndex(
												folderHit ? null : runningDropIndex(info.point.x)
											);
										}}
										onDragEnd={(_, info) => {
											const folderHit = folderAtPoint(
												info.point.x,
												info.point.y,
												"[data-dock-folder-id]"
											);
											const index = folderHit ? null : runningDropIndex(info.point.x);
											setPinInsertIndex(null);
											setFolderDropTarget(null);
											// The click that ends a drag isn't a click on the app.
											setTimeout(() => {
												runningDragRef.current = false;
											}, 0);
											if (folderHit) {
												void pinRunningApp(app, { folderId: folderHit });
											} else if (index !== null) {
												void pinRunningApp(app, { topIndex: index });
											}
										}}
										onContextMenu={(e) => handleContextMenu(e, app)}
										onMouseEnter={() => setHoveredApp(itemKey(app))}
										onMouseLeave={() => {
											if (!isPreviewHoveredRef.current) {
												setHoveredApp(null);
												setPressedApp(null);
											}
										}}
										onMouseDown={(e) => {
											if (e.button === 1) e.preventDefault();
										}}
										onAuxClick={(e) => handleMiddleClick(e, app)}
										onClick={(e) => {
											e.stopPropagation();
											if (!runningDragRef.current) handleAppClick(app);
										}}
									>
										<AnimatePresence>
											{dockPreviewEnabled &&
												previewData &&
												previewData.id === itemKey(app) &&
												hoveredApp === itemKey(app) && (
													<motion.div
														className={`preview-tooltip ${previewData.previews.length > 1 ? "multi" : ""}`}
														initial={{ opacity: 0, y: 10, scale: 0.95 }}
														animate={{ opacity: 1, y: 0, scale: 1 }}
														exit={{ opacity: 0, scale: 0.95 }}
														transition={{ duration: 0.15 }}
														onMouseEnter={() => {
															isPreviewHoveredRef.current = true;
														}}
														onMouseLeave={() => {
															isPreviewHoveredRef.current = false;
															setHoveredApp(null);
															setPressedApp(null);
														}}
													>
														<div className="preview-items">
															{previewData.previews.map((prev, idx) => (
																<div
																	key={prev.hwnd}
																	className="preview-item"
																	onClick={(e) => handlePreviewActivate(e, prev.hwnd)}
																>
																	{prev.image ? (
																		<img
																			src={prev.image}
																			alt={t("dock.preview.imageAlt", { index: idx })}
																		/>
																	) : (
																		<div className="preview-placeholder" aria-hidden="true">
																			<svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5">
																				<rect x="3" y="4" width="18" height="16" rx="2"></rect>
																				<line x1="3" y1="9" x2="21" y2="9"></line>
																			</svg>
																		</div>
																	)}
																	<div className="preview-label" title={prev.title || app.name}>
																												{prev.title || app.name}
																										</div>
																	<button
																		className="preview-close-btn"
																		onClick={(e) => handleClosePreview(e, prev.hwnd)}
																		title={t("dock.tooltip.closeWindow")}
																	>
																		<svg
																			width="10"
																			height="10"
																			viewBox="0 0 24 24"
																			fill="none"
																			stroke="currentColor"
																			strokeWidth="3"
																			strokeLinecap="round"
																		>
																			<line x1="18" y1="6" x2="6" y2="18"></line>
																			<line x1="6" y1="6" x2="18" y2="18"></line>
																		</svg>
																	</button>
																</div>
															))}
														</div>
													</motion.div>
												)}
										</AnimatePresence>
										{(!dockPreviewEnabled ||
											(dockPreviewEnabled && hoveredApp === itemKey(app) && !previewData)) && (
											<div className="tooltip">{app.name}</div>
										)}
										<motion.div
											className="dock-icon"
											variants={iconVariants}
											animate={
												pressedApp === itemKey(app)
													? "tap"
													: hoveredApp === itemKey(app) && !isDragging
														? "hover"
														: "idle"
											}
											onPointerDown={() => setPressedApp(itemKey(app))}
											onPointerUp={() => setPressedApp(null)}
											onPointerCancel={() => setPressedApp(null)}
										>
											{(() => {
												const isHost = isBrowserHost(app.path);
												const cacheKey = isHost
													? `${app.path}:${app.name.toLowerCase()}`
													: app.hwnd
														? `${app.path}-${app.hwnd}`
														: app.path;
												// Running host items must not use the shared path fallback: the
												// browser and its PWAs share one path, so it would leak one item's
												// icon onto the others.
												const allowPathFallback = !isHost || !app.is_running;
												const icon =
													customIcons[cacheKey] ||
													(allowPathFallback && customIcons[app.path]) ||
													iconsRef.current[dockIconKey(app, isHost)] ||
													iconsRef.current[cacheKey] ||
													(allowPathFallback && iconsRef.current[app.path]) ||
													app.icon ||
													(app.path === "bloom-settings"
														? "/bloom-settings-sliders.png"
														: undefined);
												const isBloomOrSettings =
													app.name.toLowerCase() === "settings" ||
													app.name.toLowerCase() === "bloom" ||
													app.path.toLowerCase().includes("bloom.exe");
												return icon ? (
													<img
														src={icon}
														alt={app.name}
														className={
															icon === "/bloom-settings-sliders.png"
																? "bloom-settings-icon"
																: isBloomOrSettings && app.path !== "bloom-settings"
																	? "bloom-icon-img"
																	: ""
														}
														draggable={false}
													/>
												) : (
													<div className="fallback-icon">{app.name[0]}</div>
												);
											})()}
										</motion.div>
										{app.is_running && (
											<WindowDots
												count={app.all_hwnds?.length ?? 1}
												background={app.is_background}
											/>
										)}
									</motion.div>
								))}

								{dockExtrasPosition === "right" && dockExtras.length > 0 && (
									<>
										<div
											className="dock-app-divider"
											role="separator"
											aria-orientation="vertical"
										/>
										{dockExtras.map((extra) => renderExtra(extra))}
									</>
								)}
								{dockShowHiddenIcons && (
									<motion.button
										ref={trayButtonRef}
										className="dock-icon-wrapper dock-tray-toggle"
										type="button"
										aria-label={t("dock.tray.title")}
										aria-expanded={showTrayPopup}
										aria-haspopup="dialog"
										aria-controls={showTrayPopup ? "dock-tray-popup" : undefined}
										onMouseEnter={() => setHoveredApp("tray-overflow")}
										onMouseLeave={() => setHoveredApp(null)}
										onClick={(event) => {
											event.stopPropagation();
											if (showTrayPopup) closePopup();
											else {
												closeMenu();
												if (openFolderId) closeFolder();
												setShowAddPopup(false);
												setAddTargetFolderId(null);
												setHoveredApp(null);
												setPreviewData(null);
												setShowTrayPopup(true);
											}
										}}
									>
										<span className="tooltip">{t("dock.tray.title")}</span>
										<motion.span
											className="dock-icon"
											variants={iconVariants}
											animate={hoveredApp === "tray-overflow" ? "hover" : "idle"}
											whileTap="tap"
										>
											<ChevronUp />
										</motion.span>
									</motion.button>
								)}
							</motion.div>
						)}
					</AnimatePresence>
				</motion.div>
			</div>

			{draggedTopEntry && (
				<div
					ref={dragGhostRef}
					className={`dock-drag-ghost${dockIconOnly ? " dock-icon-only" : ""}${mergeTargetKey || folderDropTarget ? " is-absorbed" : ""}`}
					style={{
						transform: `translate3d(${dragGhostPosRef.current.left}px, ${dragGhostPosRef.current.top}px, 0)`
					}}
					aria-hidden="true"
				>
					{draggedTopEntry.kind === "folder" ? (
						(() => {
							const icons = draggedTopEntry.apps
								.map(({ app }) => resolveAppIcon(app))
								.filter((icon): icon is ResolvedIcon => !!icon);
							return (
								<div className="dock-icon-wrapper dock-folder-wrapper">
									<div className="dock-icon dock-folder-icon">
										<FolderIconArt
											icons={icons}
											customIcon={
												customIcons[
													folderIconKey(draggedTopEntry.folder.id)
												] ?? null
											}
										/>
									</div>
								</div>
							);
						})()
					) : (
						(() => {
							const app = draggedTopEntry.app;
							const resolved = resolveAppIcon(app);
							return (
								<div className="dock-icon-wrapper">
									<div className="dock-icon">
										{resolved ? (
											<img
												src={resolved.src}
												alt=""
												className={resolved.className ?? ""}
												draggable={false}
											/>
										) : (
											<div className="fallback-icon">{app.name[0]}</div>
										)}
									</div>
								</div>
							);
						})()
					)}
				</div>
			)}

			<AnimatePresence>
				{openFolder && (
					<DockFolderPanel
						key={openFolder.id}
						folder={openFolder}
						apps={openFolderApps}
						resolveIcon={resolveAppIcon}
						customIcon={customIcons[folderIconKey(openFolder.id)] ?? null}
						panelLeft={folderPanelLeft}
						panelWidth={openFolderPanelWidth}
						arrowX={folderArrowX}
						originX={folderAnchorX}
						originY={folderAnchorY}
						bottom={popupBottom + 18}
						editing={renamingFolderId === openFolder.id}
						dropTargetKey={dropTargetKey}
						highlightDrop={folderDropTarget === openFolder.id}
						containerRef={folderPanelRef}
						onSettled={reportMenuRect}
						onAddApps={() => openAddAppPopup(openFolder.id)}
						onRename={(name) => renameFolderById(openFolder.id, name)}
						onRenameDone={() => {
							setRenamingFolderId(null);
							requestAnimationFrame(() => folderPanelRef.current?.focus());
						}}
						onStartRename={() => setRenamingFolderId(openFolder.id)}
						onFolderContextMenu={(event) =>
							handleFolderContextMenu(event, openFolder.id)
						}
						onAppActivate={(app) => {
							if (contextMenu) closeMenu();
							void handleAppClick(app);
						}}
						onAppContextMenu={(event, app) =>
							handleContextMenu(event, app, openFolder.id)
						}
						onAppMiddleClick={handleMiddleClick}
						onReorder={(orderedKeys) => reorderFolderApps(openFolder.id, orderedKeys)}
						onDropOnDock={(appKey, clientX, clientY) =>
							dropFolderAppOnDock(openFolder.id, appKey, clientX, clientY)
						}
					/>
				)}
			</AnimatePresence>

			{contextMenu && (
				<div
					ref={menuRef}
					className="context-menu"
					style={{
						left: (menuPos?.left ?? contextMenu.x) / scale,
						top: (menuPos?.top ?? contextMenu.y) / scale,
						visibility: menuPos ? "visible" : "hidden",
						zoom: scale
					}}
					onClick={(e) => e.stopPropagation()}
				>
					{!contextMenu.extra &&
						!contextMenu.taskView &&
						!contextMenu.folderId &&
						(!contextMenu.app || contextMenu.app.path === "start") && (
							<div
								style={{
									maxHeight: Math.max(64, window.innerHeight / scale - 200),
									overflowY: "auto"
								}}
							>
								{(contextMenu.app
									? [
											["installed-apps", t("ui.dock.installedApps")],
											["power-options", t("ui.dock.powerOptions")],
											["device-manager", t("ui.dock.deviceManager")],
											["network-connections", t("ui.dock.networkConnections")],
											["disk-management", t("ui.dock.diskManagement")],
											["computer-management", t("ui.dock.computerManagement")],
											["task-manager", t("ui.dock.taskManager")],
											["widgets", t("ui.dock.addWidgets")],
											["settings", t("settings.title")]
										]
									: [
											["task-manager", t("ui.dock.taskManager")],
											["widgets", t("ui.dock.addWidgets")],
											["taskbar-settings", t("ui.dock.taskbarSettings")]
										]
								).map(([action, label]) => (
									<div
										key={action}
										className="menu-item"
										onClick={() => {
											closeMenu();
											if (action === "widgets") {
												invoke("widgets_open_gallery").catch(showActionError);
											} else {
												invoke("open_system_action", { action }).catch(
													showActionError
												);
											}
										}}
									>
										{label}
									</div>
								))}
								<div className="menu-divider" />
							</div>
						)}
					{contextMenu.extra ? (
						<>
							<div
								className="menu-item"
								onClick={() => {
									const extra = contextMenu.extra!;
									closeMenu();
									handleExtraClick(extra);
								}}
							>
								{t("ui.dock.open")}
							</div>
							{contextMenu.extra.kind === "drive" && contextMenu.extra.removable && (
								<div className="menu-item" onClick={() => ejectExtra(contextMenu.extra!)}>
									{t("ui.dock.eject")}
								</div>
							)}
							{contextMenu.extra.kind === "drive" && (
								<>
									<div className="menu-divider" />
									<div
										className="menu-item quit"
										onClick={() => hideDriveFromDock(contextMenu.extra!)}
									>
										{t("ui.dock.removeFromDock")}
									</div>
								</>
							)}
							{contextMenu.extra.kind === "custom" && (
								<>
									<div className="menu-divider" />
									<div
										className="menu-item quit"
										onClick={() => removeExtraFromDock(contextMenu.extra!)}
									>
										{t("ui.dock.removeFromDock")}
									</div>
								</>
							)}
						</>
					) : contextMenu.taskView ? (
						<>
							<div
								className="menu-item"
								onClick={() => {
									closeMenu();
									openTaskView();
								}}
							>
								{t("ui.dock.openTaskView")}
							</div>
							<div className="menu-divider" />
							<div className="menu-item" onClick={hideTaskView}>
								{t("ui.dock.hideTaskView")}
							</div>
						</>
					) : contextMenu.folderId && !contextMenu.app ? (
						<>
							{(() => {
								const folder = dockLayout.folders.find(
									(entry) => entry.id === contextMenu.folderId
								);
								if (!folder) return null;
								const folderKey = folderIconKey(folder.id);
								return (
									<>
										<div
											className="menu-item"
											onClick={() => {
												closeMenu();
												openFolderPanel(folder.id);
											}}
										>
											{t("dock.folders.menu.open")}
										</div>
										<div
											className="menu-item"
											onClick={() => {
												closeMenu();
												openFolderPanel(folder.id, { editing: true });
											}}
										>
											{t("dock.folders.rename")}
										</div>
										<div
											className="menu-item"
											onClick={() => {
												iconPickerTargetRef.current = folderKey;
												closeMenu();
												setTimeout(() => {
													document.getElementById("icon-file-input")?.click();
												}, 50);
											}}
										>
											{t("dock.menu.changeIcon")}
										</div>
										{customIcons[folderKey] && (
											<div
												className="menu-item"
												onClick={() => {
													void clearFolderCustomIcon(folder.id);
													closeMenu();
												}}
											>
												{t("dock.menu.resetIcon")}
											</div>
										)}
										<div className="menu-divider" />
										<div
											className="menu-item"
											onClick={() => {
												closeMenu();
												openAddAppPopup(folder.id);
											}}
										>
											{t("dock.folders.menu.addApps")}
										</div>
										<div className="menu-divider" />
										{folder.items.length > 0 ? (
											<div
												className="menu-item"
												onClick={() => {
													closeMenu();
													ungroupFolderById(folder.id);
												}}
											>
												{t("dock.folders.menu.ungroup")}
											</div>
										) : (
											<div
												className="menu-item quit"
												onClick={() => {
													closeMenu();
													ungroupFolderById(folder.id);
												}}
											>
												{t("dock.folders.menu.removeEmpty")}
											</div>
										)}
									</>
								);
							})()}
						</>
					) : contextMenu.app ? (
						<>
							{contextMenu.app.path !== "start" && (
								<div className="menu-item" onClick={() => togglePin(contextMenu.app!)}>
									{contextMenu.app.is_pinned ? t("dock.menu.unpin") : t("dock.menu.pin")}
								</div>
							)}
							{contextMenu.folderId && contextMenu.app.is_pinned && (
								<div
									className="menu-item"
									onClick={() => {
										const key = pinnedKeyFor(contextMenu.app!);
										if (key) removeAppFromFolderById(key, contextMenu.folderId);
										closeMenu();
									}}
								>
									{t("dock.folders.menu.removeFromFolder")}
								</div>
							)}
							{contextMenu.app.is_pinned && contextMenu.app.path !== "start" && (
								<>
									<div
										className="menu-item has-submenu"
										onMouseEnter={() => setActiveSubmenu("folders")}
										onMouseLeave={() => setActiveSubmenu(null)}
									>
										{t("dock.folders.menu.moveToFolder")}
										<span className="submenu-arrow">▶</span>
										<div className="submenu" data-submenu="folders">
											{dockLayout.folders
												.filter((folder) => folder.id !== contextMenu.folderId)
												.map((folder) => (
													<div
														key={folder.id}
														className="menu-item"
														onClick={() => {
															const key = pinnedKeyFor(contextMenu.app!);
															if (key) moveAppToFolderById(key, folder.id);
															closeMenu();
														}}
													>
														{folderName(folder)}
													</div>
												))}
											{dockLayout.folders.length > 0 && (
												<div className="menu-divider" />
											)}
											<div
												className="menu-item"
												onClick={() => {
													const key = pinnedKeyFor(contextMenu.app!);
													if (key) {
														newFolderFromApp(key, contextMenu.folderId);
													}
													closeMenu();
												}}
											>
												{t("dock.folders.menu.newFolderWithApp")}
											</div>
										</div>
									</div>
									<div className="menu-divider" />
									<div
										className="menu-item"
										onClick={() => {
											const isHost = isBrowserHost(contextMenu.app!.path);
											const ck = isHost
												? `${contextMenu.app!.path}:${contextMenu.app!.name.toLowerCase()}`
												: contextMenu.app!.path;
											iconPickerTargetRef.current = ck;
											closeMenu();
											setTimeout(() => {
												document.getElementById("icon-file-input")?.click();
											}, 50);
										}}
									>
										{t("dock.menu.changeIcon")}
									</div>
									{(() => {
										const isHost = isBrowserHost(contextMenu.app!.path);
										const ck = isHost
											? `${contextMenu.app!.path}:${contextMenu.app!.name.toLowerCase()}`
											: contextMenu.app!.path;
										return customIcons[ck] ? (
											<div
												className="menu-item"
												onClick={() => {
													handleRemoveCustomIcon(contextMenu.app!);
													closeMenu();
												}}
											>
												{t("dock.menu.resetIcon")}
											</div>
										) : null;
									})()}
								</>
							)}
							{!contextMenu.app.is_pinned &&
								contextMenu.app.is_running &&
								contextMenu.app.path !== "start" &&
								!dockShowHiddenIcons &&
								!!contextMenu.app.tray_ids?.length && (
									<>
										<div className="menu-divider" />
										<div
											className="menu-item"
											onClick={() => toggleHiddenBackground(contextMenu.app!)}
										>
											{hiddenBackgroundPaths.includes(contextMenu.app.path.toLowerCase())
												? t("dock.menu.showInBackground")
												: t("dock.menu.hideInBackground")}
										</div>
									</>
								)}
							<div className="menu-divider" />
							<div
								className="menu-item"
								onClick={() => {
									openAddAppPopup(null);
									closeMenu();
								}}
							>
								{t("dock.menu.addApp")}
							</div>
							<div
								className="menu-item has-submenu"
								onMouseEnter={() => setActiveSubmenu("bloom")}
								onMouseLeave={() => setActiveSubmenu(null)}
							>
								{t("dock.menu.bloomOptions")}
								<span className="submenu-arrow">▶</span>
								<div className="submenu" data-submenu="bloom">
									<div
										className="menu-item"
										onClick={() => {
											invoke("open_settings_window");
											closeMenu();
										}}
									>
										{t("dock.options.openSettings")}
									</div>
									<div className="menu-item" onClick={() => invoke("restart_bloom")}>
										{t("dock.options.restart")}
									</div>
									<div
										className="menu-item"
										onClick={() => {
											handleClearIconCache();
											closeMenu();
										}}
									>
										{t("dock.options.clearIconCache")}
									</div>
									{hiddenBackgroundPaths.length > 0 && (
										<div
											className="menu-item"
											onClick={() => {
												saveHiddenBackgroundPaths([]);
												closeMenu();
											}}
										>
											{t("dock.options.showHiddenBackground")}
										</div>
									)}
									<div className="menu-divider" />
									<div className="menu-item quit" onClick={() => invoke("quit_bloom")}>
										{t("dock.options.quit")}
									</div>
								</div>
							</div>
							{(() => {
								// App actions sit together just above Close, like the taskbar's
								// jump list: the app's tray menus, then a new instance.
								const app = contextMenu.app!;
								const canOpenNew = app.is_running && app.path !== "start";
								if (!app.tray_ids?.length && !canOpenNew) return null;
								return (
									<>
										<div className="menu-divider" />
										{app.tray_ids?.map((id, index, ids) => (
											<div key={id} className="menu-item" onClick={() => void openTrayMenu(id)}>
												{ids.length > 1
													? t("ui.dock.trayMenuValue1", { value1: index + 1 })
													: t("ui.dock.appTrayMenu")}
											</div>
										))}
										{canOpenNew && (
											<div
												className="menu-item"
												onClick={() => {
													handleNewInstance(app);
													closeMenu();
												}}
											>
												{t("dock.menu.openNewInstance")}
											</div>
										)}
									</>
								);
							})()}
							{contextMenu.app.is_running && !contextMenu.app.is_background && (
								<>
									{contextMenu.app.path === "start" && !contextMenu.app.tray_ids?.length && (
										<div className="menu-divider" />
									)}
									<div
										className="menu-item quit"
										onClick={async () => {
											// Close every window of the item, like the taskbar's
											// "Close all windows", not just the first one.
											const app = contextMenu.app;
											const hwnds =
												app?.all_hwnds?.map(([hwnd]) => hwnd) ?? (app?.hwnd ? [app.hwnd] : []);
											closeMenu();
											try {
												await Promise.all(hwnds.map((hwnd) => invoke("close_window", { hwnd })));
											} catch (error) {
												console.error("Failed to close dock windows:", error);
												showActionError(t("dock.toast.actionFailed"));
											}
										}}
									>
										{t("ui.dock.close")}{" "}
										{contextMenu.app.all_hwnds && contextMenu.app.all_hwnds.length > 1
											? t("ui.dock.allWindows")
											: t("ui.dock.window")}
									</div>
								</>
							)}
						</>
					) : (
						<>
							<div
								className="menu-item"
								onClick={() => {
									createNewFolder({ editing: true });
									closeMenu();
								}}
							>
								{t("dock.folders.menu.newFolder")}
							</div>
							<div
								className="menu-item"
								onClick={() => {
									openAddAppPopup(null);
									closeMenu();
								}}
							>
								{t("dock.menu.addApp")}
							</div>
							<div
								className="menu-item has-submenu"
								onMouseEnter={() => setActiveSubmenu("bloom")}
								onMouseLeave={() => setActiveSubmenu(null)}
							>
								{t("dock.menu.bloomOptions")}
								<span className="submenu-arrow">▶</span>
								<div className="submenu" data-submenu="bloom">
									<div
										className="menu-item"
										onClick={() => {
											invoke("open_settings_window");
											closeMenu();
										}}
									>
										{t("dock.options.openSettings")}
									</div>
									<div className="menu-item" onClick={() => invoke("restart_bloom")}>
										{t("dock.options.restart")}
									</div>
									<div
										className="menu-item"
										onClick={() => {
											handleClearIconCache();
											closeMenu();
										}}
									>
										{t("dock.options.clearIconCache")}
									</div>
									{hiddenBackgroundPaths.length > 0 && (
										<div
											className="menu-item"
											onClick={() => {
												saveHiddenBackgroundPaths([]);
												closeMenu();
											}}
										>
											{t("dock.options.showHiddenBackground")}
										</div>
									)}
									<div className="menu-divider" />
									<div className="menu-item quit" onClick={() => invoke("quit_bloom")}>
										{t("dock.options.quit")}
									</div>
								</div>
							</div>
						</>
					)}
				</div>
			)}

			<input
				id="icon-file-input"
				type="file"
				accept=".png,.ico,.jpg,.jpeg,.svg,.bmp"
				style={{ display: "none" }}
				onChange={handleIconFileSelect}
			/>

			{showTrayPopup && trayTooltip && (
				<span
					className="tooltip tray-icon-tooltip"
					role="tooltip"
					style={{ zoom: scale, left: trayTooltip.left, top: trayTooltip.top }}
				>
					{trayTooltip.name}
				</span>
			)}

			<AnimatePresence>
				{showTrayPopup && (
					<div
						className="add-popup-anchor tray-popup-anchor"
						style={{
							zoom: scale,
							// Tuck the card behind the pill like Add App so the seam reads
							// as attached, instead of hovering above the dock.
							bottom: popupBottom,
							left: trayPopupLayout.left,
							width: trayPopupWidth
						}}
					>
						<motion.div
							ref={trayPopupRef}
							id="dock-tray-popup"
							className="add-app-popup tray-popup"
							role="dialog"
							aria-label={t("dock.tray.title")}
							tabIndex={-1}
							style={{
								transformOrigin: "bottom right",
								maxHeight: Math.max(100, window.innerHeight / scale - popupBottom - 46)
							}}
							initial={{ opacity: 0, scaleY: 0 }}
							animate={{ opacity: 1, scaleY: 1 }}
							exit={{ opacity: 0, scaleY: 0, transition: { duration: 0.16, ease: "easeIn" } }}
							transition={{
								opacity: { duration: 0.15 },
								scaleY: { type: "spring", stiffness: 300, damping: 28, mass: 0.9 }
							}}
							onClick={(event) => event.stopPropagation()}
						>
							<div
								className="tray-popup-grid"
								style={{ gridTemplateColumns: `repeat(${trayColumns}, minmax(0, 1fr))` }}
							>
								{hiddenTrayApps.flatMap((app) =>
									app.tray_ids.map((trayId, index) => {
										const name = trayIconLabel(app, index);
										const fallbackIds = trayInteractionIds(app, trayId);
										return (
											<button
												key={trayId}
												type="button"
												className="tray-popup-icon"
												onMouseEnter={(event) => {
													const rect = event.currentTarget.getBoundingClientRect();
													setTrayTooltip({
														name,
														left: (rect.left + rect.width / 2) / scale,
														top: rect.top / scale - 36
													});
												}}
												onMouseLeave={() => setTrayTooltip(null)}
												onBlur={() => setTrayTooltip(null)}
												aria-label={
													app.tray_ids.length > 1
														? t("dock.tray.iconLabel", { name, index: index + 1 })
														: name
												}
												onClick={() => {
													closePopup();
													void activateTrayApp(fallbackIds).catch(showActionError);
												}}
												onContextMenu={(event) => {
													event.preventDefault();
													event.stopPropagation();
													void openTrayMenu(fallbackIds);
												}}
											>
												{iconsRef.current[dockIconKey(app, isBrowserHost(app.path))] ? (
													<img
														src={iconsRef.current[dockIconKey(app, isBrowserHost(app.path))]}
														alt=""
														draggable={false}
													/>
												) : (
													<span className="popup-app-initial">{app.name[0]}</span>
												)}
											</button>
										);
									})
								)}
							</div>
							{hiddenTrayApps.length === 0 && (
								<p className="popup-empty" role="status">
									{t("dock.tray.empty")}
								</p>
							)}
						</motion.div>
					</div>
				)}
			</AnimatePresence>

			<AnimatePresence>
				{showAddPopup && (
					<AddAppPopup
						containerRef={popupRef}
						onClose={closePopup}
						onAdd={(app: AppInfo) => {
							if (addTargetFolderId) {
								const folderId = addTargetFolderId;
								void addAppToFolder(app, folderId).then((added) => {
									if (!added) return;
									setShowAddPopup(false);
									setAddTargetFolderId(null);
									openFolderPanel(folderId);
								});
								return;
							}
							void togglePin(app);
							closePopup();
						}}
						onSettled={reportMenuRect}
						scale={scale}
						runningApps={activeApps}
						pinned={pinnedApps}
						targetFolder={
							addTargetFolderId
								? (dockLayout.folders.find((folder) => folder.id === addTargetFolderId) ??
									null)
								: null
						}
						bottom={popupBottom}
					/>
				)}
			</AnimatePresence>

			<AnimatePresence>
				{toast && (
					<motion.div
						className="dock-toast"
						initial={{ opacity: 0, y: 10 }}
						animate={{ opacity: 1, y: 0 }}
						exit={{ opacity: 0, y: 10 }}
						transition={{ duration: 0.2 }}
						style={{ zoom: scale }}
					>
						{toast}
					</motion.div>
				)}
			</AnimatePresence>
		</div>
	);
});

function AddAppPopup({
	onClose,
	onAdd,
	onSettled,
	containerRef,
	scale,
	runningApps,
	pinned,
	targetFolder,
	bottom
}: {
	onClose: () => void;
	onAdd: (app: AppInfo) => void;
	onSettled: () => void;
	containerRef: React.RefObject<HTMLDivElement | null>;
	scale: number;
	runningApps: AppInfo[];
	pinned: AppInfo[];
	targetFolder: DockFolder | null;
	bottom: number;
}) {
	useTranslation();
	const targetItems = useMemo(() => new Set(targetFolder?.items ?? []), [targetFolder]);
	const targetFull = !!targetFolder && targetFolder.items.length >= MAX_FOLDER_ITEMS;
	const inTargetFolder = useCallback(
		(app: AppInfo) => {
			if (!targetFolder) return false;
			const matched = pinned.find((pin) => isSameApp(pin, app));
			return !!matched && targetItems.has(itemKey(matched));
		},
		[pinned, targetFolder, targetItems]
	);
	const pinnedMatch = useCallback(
		(app: AppInfo) => pinned.some((pin) => isSameApp(pin, app)),
		[pinned]
	);
	const [apps, setApps] = useState<AppInfo[]>([]);
	const [search, setSearch] = useState("");
	const [debouncedSearch, setDebouncedSearch] = useState("");
	const [loading, setLoading] = useState(true);
	const [listIcons, setListIcons] = useState<Record<string, string>>({});
	const [selectedIndex, setSelectedIndex] = useState(0);
	const inputRef = useRef<HTMLInputElement>(null);
	const listRef = useRef<HTMLDivElement>(null);
	const mountedRef = useRef(false);

	useEffect(() => {
		const timer = setTimeout(() => setDebouncedSearch(search), 150);
		return () => clearTimeout(timer);
	}, [search]);

	useEffect(() => {
		inputRef.current?.focus();
	}, []);

	// Reset selection when search changes
	useEffect(() => {
		setSelectedIndex(0);
	}, [debouncedSearch]);

	// Running, unpinned apps — already in memory, so the default view is
	// instant and relevant instead of the first 20 alphabetical installs.
	// Pinned matching is fuzzy: a pinned .lnk and its running .exe are the
	// same app and must not show up as pinnable again.
	const runningSuggestions = useMemo(
		() =>
			runningApps.filter(
				(a) =>
					a.path !== "start" &&
					(targetFolder ? !inTargetFolder(a) : !pinnedMatch(a))
			),
		[runningApps, pinnedMatch, targetFolder, inTargetFolder]
	);

	const sections = useMemo(() => {
		const s = debouncedSearch.trim().toLowerCase();
		// No query: running apps first, then the full installed list.
		// Already-pinned entries are excluded; in folder mode, apps already in
		// that folder are excluded instead, so pins from elsewhere can move in.
		if (!s) {
			const runningIds = new Set(runningSuggestions.map((a) => itemKey(a)));
			const rest = apps.filter(
				(a) =>
					a.path !== "start" &&
					!inTargetFolder(a) &&
					(targetFolder || !pinnedMatch(a)) &&
					!runningIds.has(itemKey(a))
			);
			const out: { title: string | null; items: AppInfo[] }[] = [];
			if (runningSuggestions.length > 0)
				out.push({ title: t("dock.addApp.running"), items: runningSuggestions });
			if (rest.length > 0) out.push({ title: t("dock.addApp.allApps"), items: rest });
			return out;
		}
		const starts: AppInfo[] = [];
		const contains: AppInfo[] = [];
		for (const a of apps) {
			// Search covers everything, including pinned — unlike the browse
			// view, which skips what's already on the dock.
			if (a.path === "start") continue;
			const n = a.name.toLowerCase();
			if (n.startsWith(s)) starts.push(a);
			else if (n.includes(s)) contains.push(a);
		}
		const byName = (x: AppInfo, y: AppInfo) => x.name.localeCompare(y.name);
		starts.sort(byName);
		contains.sort(byName);
		return [{ title: null, items: [...starts, ...contains] }];
	}, [
		apps,
		debouncedSearch,
		inTargetFolder,
		pinnedMatch,
		runningSuggestions,
		targetFolder
	]);

	// Flat selectable list; section headers are not selectable.
	const flat = useMemo(() => sections.flatMap((s) => s.items), [sections]);
	const flatIndex = useMemo(() => new Map(flat.map((a, i) => [a, i])), [flat]);

	// Keep selection in range as results narrow.
	useEffect(() => {
		setSelectedIndex((i) => Math.min(i, Math.max(0, flat.length - 1)));
	}, [flat.length]);

	// Scroll selected item into view on keyboard nav only — never on mount,
	// where it yanks the freshly-opened list and reads as jitter.
	useEffect(() => {
		if (!mountedRef.current) {
			mountedRef.current = true;
			return;
		}
		if (!listRef.current) return;
		const row = listRef.current.querySelector(
			`[data-idx="${selectedIndex}"]`
		) as HTMLElement | null;
		if (row) row.scrollIntoView({ block: "nearest" });
	}, [selectedIndex]);

	useEffect(() => {
		const load = async () => {
			try {
				const res = await invoke<AppInfo[]>("get_installed_apps");
				setApps(res.sort((a, b) => a.name.localeCompare(b.name)));
			} finally {
				setLoading(false);
			}
		};
		load();
		// Apps installed since the list was made (a web app just installed from
		// the browser) appear once a fresh scan finishes.
		invoke("refresh_installed_apps").catch(() => {});
		const unlisten = listen("installed-apps-updated", () => void load());
		return () => {
			unlisten.then((f) => f());
		};
	}, []);

	useEffect(() => {
		const handleKeyDown = (e: KeyboardEvent) => {
			if (e.key === "Escape") {
				onClose();
				return;
			}
			if (e.key === "ArrowDown") {
				e.preventDefault();
				setSelectedIndex((i) => Math.min(i + 1, flat.length - 1));
			} else if (e.key === "ArrowUp") {
				e.preventDefault();
				setSelectedIndex((i) => Math.max(i - 1, 0));
			} else if (e.key === "Enter") {
				e.preventDefault();
				const target = flat[selectedIndex];
				if (!target || targetFull) return;
				// Already in the target folder / on the dock: dismiss, never pin twice.
				if (targetFolder ? inTargetFolder(target) : pinnedMatch(target)) onClose();
				else onAdd(target);
			}
		};
		const handleMouseDown = (e: MouseEvent) => {
			const popup = containerRef.current;
			if (popup && !popup.contains(e.target as Node)) {
				onClose();
			}
		};
		const handleBlur = () => onClose();
		window.addEventListener("keydown", handleKeyDown);
		window.addEventListener("blur", handleBlur);
		document.addEventListener("mousedown", handleMouseDown, true);
		return () => {
			window.removeEventListener("keydown", handleKeyDown);
			window.removeEventListener("blur", handleBlur);
			document.removeEventListener("mousedown", handleMouseDown, true);
		};
	}, [
		onClose,
		containerRef,
		flat,
		selectedIndex,
		onAdd,
		pinnedMatch,
		targetFolder,
		inTargetFolder,
		targetFull
	]);

	const fetchedPathsRef = useRef<Set<string>>(new Set());
	const activeRef = useRef(true);

	useEffect(() => {
		activeRef.current = true;
		return () => {
			activeRef.current = false;
			fetchedPathsRef.current.clear();
		};
	}, []);

	// Fetch visible icons in parallel batches and commit each batch at once.
	// Row and icon boxes are fixed-size and images fade in via onLoad, so late
	// icons never move layout.
	const fetchIconsForPaths = useCallback((paths: string[]) => {
		const toFetch = paths.filter((p) => {
			if (fetchedPathsRef.current.has(p)) return false;
			fetchedPathsRef.current.add(p);
			return true;
		});
		if (toFetch.length === 0) return;

		const BATCH_SIZE = 25;
		void (async () => {
			for (let i = 0; i < toFetch.length; i += BATCH_SIZE) {
				if (!activeRef.current) return;
				const chunk = toFetch.slice(i, i + BATCH_SIZE);
				const pairs = await Promise.all(
					chunk.map(async (path) => {
						try {
							const icon = await invoke<string | null>("get_app_icon", { path });
							return [path, icon] as const;
						} catch (err) {
							console.error(err);
							return [path, null] as const;
						}
					})
				);
				if (!activeRef.current) return;
				const batch: Record<string, string> = {};
				for (const [path, icon] of pairs) if (icon) batch[path] = icon;
				if (Object.keys(batch).length > 0) {
					setListIcons((prev) => ({ ...prev, ...batch }));
				}
			}
		})();
	}, []);

	useEffect(() => {
		if (loading || flat.length === 0) return;
		// Eagerly fetch the first screenful so icons don't wait for the open animation.
		fetchIconsForPaths(flat.slice(0, 25).map((a) => a.path));

		const root = listRef.current;
		if (!root) return;

		const observer = new IntersectionObserver(
			(entries) => {
				const visiblePaths: string[] = [];
				for (const entry of entries) {
					if (!entry.isIntersecting) continue;
					const path = entry.target.getAttribute("data-app-path");
					if (path) visiblePaths.push(path);
					observer.unobserve(entry.target);
				}
				if (visiblePaths.length > 0) fetchIconsForPaths(visiblePaths);
			},
			{ root, rootMargin: "250px 0px" }
		);

		const rows = root.querySelectorAll<HTMLElement>("[data-app-path]");
		for (const row of rows) {
			const path = row.getAttribute("data-app-path");
			if (path && !fetchedPathsRef.current.has(path)) {
				observer.observe(row);
			}
		}

		return () => observer.disconnect();
	}, [flat, loading, fetchIconsForPaths]);

	return (
		<div className="add-popup-anchor" style={{ zoom: scale, bottom }}>
			<motion.div
				ref={containerRef}
				className="add-app-popup"
				style={{ transformOrigin: "bottom center" }}
				initial={{ opacity: 0, scaleY: 0 }}
				animate={{ opacity: 1, scaleY: 1 }}
				exit={{ opacity: 0, scaleY: 0, transition: { duration: 0.16, ease: "easeIn" } }}
				transition={{
					opacity: { duration: 0.15 },
					scaleY: { type: "spring", stiffness: 300, damping: 28, mass: 0.9 }
				}}
				onAnimationComplete={onSettled}
				onClick={(e) => e.stopPropagation()}
			>
				{targetFolder && (
					<div className={`popup-target-banner${targetFull ? " is-full" : ""}`}>
						{targetFull
							? t("dock.folders.full")
							: t("dock.folders.addAppsTo", { name: folderName(targetFolder) })}
					</div>
				)}
				<div className="popup-search-row">
					<svg
						className="popup-search-icon"
						width="14"
						height="14"
						viewBox="0 0 24 24"
						fill="none"
						stroke="currentColor"
						strokeWidth="2"
						strokeLinecap="round"
						strokeLinejoin="round"
					>
						<circle cx="11" cy="11" r="8" />
						<line x1="21" y1="21" x2="16.65" y2="16.65" />
					</svg>
					<input
						ref={inputRef}
						type="text"
						className="popup-search-input"
						placeholder={t("dock.addApp.searchPlaceholder")}
						value={search}
						onChange={(e) => setSearch(e.target.value)}
					/>
				</div>
				<div className="popup-apps-scroll" ref={listRef}>
					{loading ? (
						<div aria-hidden>
							{Array.from({ length: 8 }, (_, i) => (
								<div className="popup-app-row popup-skeleton-row" key={i}>
									<div className="popup-app-icon popup-skeleton-box" />
									<div className="popup-skeleton-line" />
								</div>
							))}
						</div>
					) : flat.length > 0 ? (
						sections.map((sec) => (
							<div key={sec.title ?? "all"}>
								{sec.title && <div className="popup-section-label">{sec.title}</div>}
								{sec.items.map((app) => {
									const gi = flatIndex.get(app) ?? 0;
									const icon = listIcons[app.path];
									const marked = targetFolder ? inTargetFolder(app) : pinnedMatch(app);
									return (
										<div
											key={`${app.path}::${app.name}`}
											data-idx={gi}
											data-app-path={app.path}
											className={`popup-app-row${gi === selectedIndex ? " selected" : ""}${marked ? " is-pinned" : ""}${targetFull ? " is-disabled" : ""}`}
											onClick={() => {
												if (targetFull) return;
												if (marked) onClose();
												else onAdd(app);
											}}
											onMouseEnter={() => setSelectedIndex(gi)}
										>
											<div className="popup-app-icon">
												{icon ? (
													<img
														key={icon}
														src={icon}
														alt=""
														draggable={false}
														style={{ opacity: 0 }}
														onLoad={(e) => {
															e.currentTarget.style.opacity = "1";
														}}
													/>
												) : (
													<span className="popup-app-initial">{app.name[0]}</span>
												)}
											</div>
											<span className="popup-app-name">{app.name}</span>
											<span className="popup-app-pin">{marked ? "✓" : "+"}</span>
										</div>
									);
								})}
							</div>
						))
					) : (
						<div className="popup-empty">
							{debouncedSearch.trim() ? t("dock.addApp.noResults") : t("dock.addApp.emptyHint")}
						</div>
					)}
				</div>
			</motion.div>
		</div>
	);
}

export default Dock;
