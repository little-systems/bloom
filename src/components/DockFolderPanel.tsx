import {
	useEffect,
	useMemo,
	useRef,
	useState,
	type CSSProperties,
	type KeyboardEvent as ReactKeyboardEvent,
	type MouseEvent as ReactMouseEvent,
	type RefObject
} from "react";
import { createPortal } from "react-dom";
import { motion } from "framer-motion";
import {
	closestCenter,
	DndContext,
	DragOverlay,
	PointerSensor,
	useSensor,
	useSensors,
	type DragEndEvent,
	type DragStartEvent
} from "@dnd-kit/core";
import { arrayMove, rectSortingStrategy, SortableContext, useSortable } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { Folder, Plus } from "lucide-react";
import { t, tCount, useTranslation } from "../i18n";
import type { AppInfo } from "../dockApps";
import {
	folderGridShape,
	MAX_FOLDER_COLUMNS,
	MAX_FOLDER_ROWS,
	type DockFolder
} from "../dockFolders";

export interface ResolvedIcon {
	src: string;
	className?: string;
}

export function folderName(folder: DockFolder): string {
	return folder.name.trim() || t("dock.folders.fallbackName");
}

export function folderPanelWidth(count: number): number {
	return Math.max(224, folderGridShape(count).columns * 66 + 24);
}

/** The folder artwork shown in the dock and on dragged cards: a frosted tile
 * with a 2×2 mosaic of the folder's apps, or a clean folder glyph when empty. */
export function FolderIconArt({
	icons,
	customIcon
}: {
	icons: ResolvedIcon[];
	customIcon?: string | null;
}) {
	if (customIcon) {
		return <img src={customIcon} alt="" className="dock-folder-custom" draggable={false} />;
	}
	const preview = icons.slice(0, 4);
	return (
		<div className="dock-folder-art" aria-hidden="true">
			<span className="dock-folder-sheet dock-folder-sheet-back" />
			<span className="dock-folder-sheet dock-folder-sheet-mid" />
			<div className="dock-folder-face">
				{preview.length > 0 ? (
					<div className={`dock-folder-mosaic count-${preview.length}`}>
						{preview.map((icon, index) => (
							<span className="dock-folder-cell" key={index}>
								<img src={icon.src} alt="" className={icon.className} draggable={false} />
							</span>
						))}
					</div>
				) : (
					<Folder className="dock-folder-glyph" strokeWidth={1.7} />
				)}
			</div>
		</div>
	);
}

function FolderAppCard({ app, icon }: { app: AppInfo; icon: ResolvedIcon | null }) {
	return (
		<div className="folder-app-icon-wrap">
			<div className="folder-app-icon">
				{icon ? (
					<img src={icon.src} alt="" className={icon.className} draggable={false} />
				) : (
					<span className="folder-app-initial">{app.name.charAt(0)}</span>
				)}
			</div>
			{app.is_running && (
				<div className="window-dots folder-app-dots" aria-hidden="true">
					{Array.from(
						{
							length: app.is_background ? 1 : Math.min(Math.max(app.all_hwnds?.length ?? 1, 1), 3)
						},
						(_, i) => (
							<div
								key={i}
								className={`active-indicator${app.is_background ? " background-indicator" : ""}`}
							/>
						)
					)}
				</div>
			)}
		</div>
	);
}

function SortableFolderApp({
	app,
	appKey,
	icon,
	dropTarget,
	onActivate,
	onContextMenu,
	onMiddleClick
}: {
	app: AppInfo;
	appKey: string;
	icon: ResolvedIcon | null;
	dropTarget: boolean;
	onActivate: () => void;
	onContextMenu: (event: ReactMouseEvent, app: AppInfo) => void;
	onMiddleClick: (event: ReactMouseEvent, app: AppInfo) => void;
}) {
	const { t } = useTranslation();
	const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({
		id: appKey
	});
	const style: CSSProperties = {
		transform: CSS.Transform.toString(transform),
		transition,
		zIndex: isDragging ? 20 : undefined
	};
	const runningLabel = app.is_running
		? app.is_background
			? `, ${t("ui.dock.runningInBackground")}`
			: `, ${tCount("ui.dock.countOpenWindows", app.all_hwnds?.length ?? 1)}`
		: "";
	return (
		<div
			ref={setNodeRef}
			style={style}
			className={`folder-app-item${isDragging ? " is-dragging" : ""}${dropTarget ? " folder-app-drop-target" : ""}`}
			data-dock-key={appKey}
			{...attributes}
			{...listeners}
			role="button"
			tabIndex={0}
			aria-label={`${app.name}${runningLabel}`}
			onClick={(event) => {
				if (isDragging) return;
				event.stopPropagation();
				onActivate();
			}}
			onKeyDown={(event) => {
				if (event.key === "Enter" || event.key === " ") {
					event.preventDefault();
					event.stopPropagation();
					onActivate();
				}
			}}
			onContextMenu={(event) => onContextMenu(event, app)}
			onMouseDown={(event) => {
				if (event.button === 1) event.preventDefault();
			}}
			onAuxClick={(event) => onMiddleClick(event, app)}
		>
			<FolderAppCard app={app} icon={icon} />
			<span className="folder-app-name">{app.name}</span>
		</div>
	);
}

export interface DockFolderPanelProps {
	folder: DockFolder;
	apps: { app: AppInfo; key: string }[];
	resolveIcon: (app: AppInfo) => ResolvedIcon | null;
	customIcon?: string | null;
	panelLeft: number;
	panelWidth: number;
	arrowX: number;
	originX: number;
	originY: number;
	bottom: number;
	editing: boolean;
	dropTargetKey?: string | null;
	highlightDrop?: boolean;
	containerRef: RefObject<HTMLDivElement | null>;
	onSettled: () => void;
	onAddApps: () => void;
	onRename: (name: string) => void;
	onRenameDone: () => void;
	onStartRename: () => void;
	onFolderContextMenu: (event: ReactMouseEvent) => void;
	onAppActivate: (app: AppInfo) => void;
	onAppContextMenu: (event: ReactMouseEvent, app: AppInfo) => void;
	onAppMiddleClick: (event: ReactMouseEvent, app: AppInfo) => void;
	onReorder: (orderedKeys: string[]) => void;
	onDropOnDock: (appKey: string, clientX: number, clientY: number) => boolean;
}

export function DockFolderPanel({
	folder,
	apps,
	resolveIcon,
	customIcon,
	panelLeft,
	panelWidth,
	arrowX,
	originX,
	originY,
	bottom,
	editing,
	dropTargetKey,
	highlightDrop,
	containerRef,
	onSettled,
	onAddApps,
	onRename,
	onRenameDone,
	onStartRename,
	onFolderContextMenu,
	onAppActivate,
	onAppContextMenu,
	onAppMiddleClick,
	onReorder,
	onDropOnDock
}: DockFolderPanelProps) {
	useTranslation();
	const [activeKey, setActiveKey] = useState<string | null>(null);
	const [draftName, setDraftName] = useState(folder.name);
	const inputRef = useRef<HTMLInputElement>(null);
	const justDraggedRef = useRef(false);
	const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 6 } }));
	const keys = useMemo(() => apps.map((entry) => entry.key), [apps]);
	const shape = folderGridShape(apps.length);
	const columns = Math.min(shape.columns, MAX_FOLDER_COLUMNS);
	const visibleRows = Math.min(shape.rows, MAX_FOLDER_ROWS);
	const gridMaxHeight = visibleRows * 69 + Math.max(0, visibleRows - 1) * 3 + 5;
	// Estimate the untransformed panel height so the starting transform can be
	// an exact 34×34 square over the dock folder icon, then stretch to the panel.
	const gridRows = apps.length ? Math.min(Math.ceil(apps.length / columns), MAX_FOLDER_ROWS) : 0;
	const gridHeight = apps.length ? gridRows * 68.6 + Math.max(0, gridRows - 1) * 3 + 1 : 0;
	const panelHeightEstimate = apps.length === 0 ? 201 : 22 + 18 + 4 + gridHeight;
	const morphScaleX = Math.min(1, 34 / panelWidth);
	const morphScaleY = Math.min(1, 34 / panelHeightEstimate);
	const morphBorderRadius = 14 / Math.sqrt(morphScaleX * morphScaleY);
	const morphDeltaX = originX - (panelLeft + panelWidth / 2);
	const morphDeltaY = originY - (window.innerHeight - bottom);
	const name = folderName(folder);
	const previewIcons = apps
		.map((entry) => resolveIcon(entry.app))
		.filter((icon): icon is ResolvedIcon => !!icon);
	const activeApp = activeKey ? (apps.find((entry) => entry.key === activeKey)?.app ?? null) : null;

	useEffect(() => {
		if (!editing) return;
		setDraftName(folder.name);
		const input = inputRef.current;
		if (!input) return;
		input.focus();
		input.select();
	}, [editing, folder.name]);

	const commitRename = () => {
		const next = draftName.trim();
		if (next && next !== folder.name) onRename(next);
		onRenameDone();
	};

	const finishDrag = () => {
		setActiveKey(null);
		window.setTimeout(() => {
			justDraggedRef.current = false;
		}, 80);
	};

	const onDragStart = (event: DragStartEvent) => {
		justDraggedRef.current = true;
		setActiveKey(String(event.active.id));
	};

	const handlePanelKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
		const target = event.target as HTMLElement | null;
		if (target?.closest("input")) return;
		const key = event.key;
		if (
			key !== "ArrowLeft" &&
			key !== "ArrowRight" &&
			key !== "ArrowUp" &&
			key !== "ArrowDown" &&
			key !== "Home" &&
			key !== "End"
		) {
			return;
		}
		const items = Array.from(
			containerRef.current?.querySelectorAll<HTMLElement>(".folder-app-item") ?? []
		);
		if (!items.length) return;
		const active = document.activeElement as HTMLElement | null;
		const currentIndex = active ? items.indexOf(active) : -1;
		let nextIndex = currentIndex;
		if (currentIndex === -1) {
			nextIndex = key === "End" || key === "ArrowLeft" || key === "ArrowUp" ? items.length - 1 : 0;
		} else if (key === "Home") {
			nextIndex = 0;
		} else if (key === "End") {
			nextIndex = items.length - 1;
		} else if (key === "ArrowLeft") {
			if (currentIndex % columns > 0) nextIndex = currentIndex - 1;
		} else if (key === "ArrowRight") {
			if (currentIndex % columns < columns - 1 && currentIndex + 1 < items.length) {
				nextIndex = currentIndex + 1;
			}
		} else if (key === "ArrowUp") {
			if (currentIndex - columns >= 0) nextIndex = currentIndex - columns;
		} else if (key === "ArrowDown") {
			if (currentIndex + columns < items.length) nextIndex = currentIndex + columns;
		}
		if (nextIndex === currentIndex && currentIndex !== -1) {
			event.preventDefault();
			return;
		}
		event.preventDefault();
		event.stopPropagation();
		items[nextIndex]?.focus();
	};

	const onDragEnd = (event: DragEndEvent) => {
		finishDrag();
		const { active, over, delta, activatorEvent } = event;
		const id = String(active.id);
		const start = activatorEvent as PointerEvent | undefined;
		const panel = containerRef.current?.getBoundingClientRect();
		if (start && typeof start.clientX === "number" && panel) {
			const clientX = start.clientX + delta.x;
			const clientY = start.clientY + delta.y;
			const outsidePanel =
				clientX < panel.left - 8 ||
				clientX > panel.right + 8 ||
				clientY < panel.top - 8 ||
				clientY > panel.bottom + 2;
			if (outsidePanel) {
				onDropOnDock(id, clientX, clientY);
				return;
			}
		}
		if (!over) return;
		if (id === String(over.id)) return;
		const oldIndex = keys.indexOf(id);
		const newIndex = keys.indexOf(String(over.id));
		if (oldIndex < 0 || newIndex < 0) return;
		onReorder(arrayMove(keys, oldIndex, newIndex));
	};

	const customStyle = {
		"--folder-columns": columns,
		"--folder-arrow-x": `${arrowX}px`
	} as CSSProperties;

	return (
		<>
			<div
				className="folder-popup-anchor"
				data-dock-folder-drop={folder.id}
				style={{ left: panelLeft, width: panelWidth, bottom }}
			>
				<motion.div
					ref={containerRef}
					className={`folder-panel${highlightDrop ? " folder-panel-drop-hover" : ""}`}
					role="dialog"
					aria-label={t("dock.folders.panelLabel", { name })}
					tabIndex={-1}
					style={{ transformOrigin: "50% 100%", ...customStyle }}
					initial={{
						opacity: 0.95,
						x: morphDeltaX,
						y: morphDeltaY,
						scaleX: morphScaleX,
						scaleY: morphScaleY,
						borderRadius: morphBorderRadius
					}}
					animate={{ opacity: 1, x: 0, y: 0, scaleX: 1, scaleY: 1, borderRadius: 20 }}
					exit={{
						opacity: 0,
						x: morphDeltaX,
						y: morphDeltaY,
						scaleX: morphScaleX,
						scaleY: morphScaleY,
						borderRadius: morphBorderRadius,
						transition: { duration: 0.16, ease: [0.32, 0, 0.67, 1] }
					}}
					transition={{
						x: { type: "spring", stiffness: 340, damping: 28, mass: 0.72 },
						y: { type: "spring", stiffness: 340, damping: 28, mass: 0.72 },
						scaleX: { type: "spring", stiffness: 270, damping: 24, mass: 0.72 },
						scaleY: { type: "spring", stiffness: 300, damping: 24, mass: 0.72 },
						borderRadius: { duration: 0.22, ease: "easeOut" },
						opacity: { duration: 0.1 }
					}}
					onAnimationComplete={onSettled}
					onClick={(event) => event.stopPropagation()}
					onKeyDown={handlePanelKeyDown}
					onContextMenu={(event) => {
						event.preventDefault();
						event.stopPropagation();
						onFolderContextMenu(event);
					}}
				>
					<motion.div
						className="folder-panel-morph-sheen"
						aria-hidden="true"
						initial={{ opacity: 1 }}
						animate={{ opacity: 0, transition: { duration: 0.22, ease: "easeOut", delay: 0.04 } }}
						exit={{ opacity: 1, transition: { duration: 0.12 } }}
					/>
					<motion.div
						className="folder-panel-content"
						initial={{ opacity: 0, y: 8, scale: 0.96 }}
						animate={{ opacity: 1, y: 0, scale: 1 }}
						exit={{ opacity: 0, transition: { duration: 0.06 } }}
						transition={{
							y: { type: "spring", stiffness: 480, damping: 30, delay: 0.07 },
							scale: { type: "spring", stiffness: 480, damping: 30, delay: 0.07 },
							opacity: { duration: 0.12, delay: 0.06 }
						}}
					>
						<span
							className="folder-panel-arrow"
							style={{ left: `${arrowX - 6}px` }}
							aria-hidden="true"
						/>
						<div className="folder-panel-header">
							{editing ? (
								<input
									ref={inputRef}
									className="folder-rename-input"
									value={draftName}
									onChange={(event) => setDraftName(event.target.value)}
									onClick={(event) => event.stopPropagation()}
									onBlur={commitRename}
									onKeyDown={(event) => {
										event.stopPropagation();
										if (event.key === "Enter") {
											event.preventDefault();
											commitRename();
										} else if (event.key === "Escape") {
											event.preventDefault();
											setDraftName(folder.name);
											onRenameDone();
										}
									}}
									aria-label={t("dock.folders.renameLabel")}
									maxLength={40}
								/>
							) : (
								<div
									className="folder-panel-title"
									title={t("dock.folders.rename")}
									onDoubleClick={(event) => {
										event.stopPropagation();
										onStartRename();
									}}
								>
									<span className="folder-panel-name">{name}</span>
								</div>
							)}
						</div>

						{apps.length === 0 ? (
							<div className="folder-panel-empty">
								<div className="folder-empty-art">
									{customIcon ? (
										<img src={customIcon} alt="" draggable={false} />
									) : (
										<Folder size={30} strokeWidth={1.4} />
									)}
								</div>
								<span className="folder-empty-title">{t("dock.folders.emptyTitle")}</span>
								<span className="folder-empty-hint">{t("dock.folders.emptyHint")}</span>
								<button
									type="button"
									className="folder-empty-add"
									onClick={(event) => {
										event.stopPropagation();
										onAddApps();
									}}
								>
									<Plus size={14} strokeWidth={2.4} />
									{t("dock.folders.addApps")}
								</button>
							</div>
						) : (
							<DndContext
								sensors={sensors}
								collisionDetection={closestCenter}
								onDragStart={onDragStart}
								onDragEnd={onDragEnd}
								onDragCancel={finishDrag}
							>
								<div className="folder-panel-scroll" style={{ maxHeight: gridMaxHeight }}>
									<SortableContext items={keys} strategy={rectSortingStrategy}>
										<div
											className="folder-app-grid"
											style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }}
										>
											{apps.map(({ app, key }, index) => (
												<motion.div
													key={key}
													initial={{ opacity: 0, y: 12, scale: 0.82 }}
													animate={{ opacity: 1, y: 0, scale: 1 }}
													transition={{
														type: "spring",
														stiffness: 520,
														damping: 30,
														delay: 0.035 + index * 0.028
													}}
													className="folder-app-slot"
												>
													<SortableFolderApp
														app={app}
														appKey={key}
														icon={resolveIcon(app)}
														dropTarget={dropTargetKey === key}
														onActivate={() => {
															if (justDraggedRef.current) return;
															onAppActivate(app);
														}}
														onContextMenu={onAppContextMenu}
														onMiddleClick={onAppMiddleClick}
													/>
												</motion.div>
											))}
										</div>
									</SortableContext>
								</div>
								{typeof document !== "undefined" &&
									createPortal(
										<DragOverlay
											zIndex={10002}
											dropAnimation={{
												duration: 170,
												easing: "cubic-bezier(0.18, 0.67, 0.6, 1.22)"
											}}
										>
											{activeApp ? (
												<div className="folder-drag-card">
													<FolderAppCard app={activeApp} icon={resolveIcon(activeApp)} />
													<span className="folder-app-name">{activeApp.name}</span>
												</div>
											) : null}
										</DragOverlay>,
										document.body
									)}
							</DndContext>
						)}
					</motion.div>
				</motion.div>
			</div>
			<motion.div
				className="folder-morph-bubble"
				style={{ left: originX - 17, top: originY - 34 }}
				initial={{ opacity: 1, scale: 1, y: 0 }}
				animate={{ opacity: 0, scale: 1.35, y: -8 }}
				transition={{ duration: 0.22, ease: "easeOut" }}
				aria-hidden="true"
			>
				<FolderIconArt icons={previewIcons} customIcon={customIcon} />
			</motion.div>
		</>
	);
}
