import {
	closestCenter,
	DndContext,
	PointerSensor,
	useSensor,
	useSensors,
	type DragEndEvent
} from "@dnd-kit/core";
import { arrayMove, rectSortingStrategy, SortableContext, useSortable } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import {
	BatteryCharging,
	Bell,
	ChevronLeft,
	ChevronRight,
	LayoutGrid,
	Moon,
	Plus,
	RotateCw,
	Settings,
	SunMoon,
	X,
	type LucideIcon
} from "lucide-react";
import { COMMAND_BUTTONS, MAX_COMMAND_BUTTONS, type CommandButtonId } from "../commandCenterButtons";
import { t, useTranslation } from "../i18n";

const BUTTON_DEFS: Record<CommandButtonId, { labelKey: string; icon: LucideIcon }> = {
	"do-not-disturb": { labelKey: "settings.commandButtons.doNotDisturb", icon: Moon },
	"energy-saver": { labelKey: "settings.commandButtons.energySaver", icon: BatteryCharging },
	"system-tray": { labelKey: "notch.commandCenter.systemTray", icon: LayoutGrid },
	"notification-center": { labelKey: "notch.commandCenter.notificationCenter", icon: Bell },
	"bloom-settings": { labelKey: "notch.commandCenter.bloomSettings", icon: Settings },
	"restart-bloom": { labelKey: "notch.commandCenter.restartBloom", icon: RotateCw },
	"night-light": { labelKey: "settings.commandButtons.nightLight", icon: SunMoon }
};

interface PlacedButtonProps {
	id: CommandButtonId;
	isFirst: boolean;
	isLast: boolean;
	onMove: (id: CommandButtonId, by: -1 | 1) => void;
	onRemove: (id: CommandButtonId) => void;
}

function PlacedButton({ id, isFirst, isLast, onMove, onRemove }: PlacedButtonProps) {
	useTranslation();
	const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({
		id
	});
	const { icon: Icon, labelKey } = BUTTON_DEFS[id];
	const name = t(labelKey);
	const moveEarlier = t("settings.commandButtons.moveEarlier", { name });
	const moveLater = t("settings.commandButtons.moveLater", { name });
	const remove = t("settings.commandButtons.remove", { name });
	return (
		<div
			ref={setNodeRef}
			style={{
				transform: CSS.Translate.toString(transform),
				transition,
				zIndex: isDragging ? 50 : "auto"
			}}
			className={`widget-pill widget-pill--placed ${isDragging ? "dragging" : ""}`}
		>
			<div {...attributes} {...listeners} className="widget-pill-drag-handle">
				<Icon size={12} strokeWidth={2} />
				<span>{name}</span>
			</div>
			<div className="widget-pill-btns">
				{!isFirst && (
					<button
						type="button"
						className="widget-pill-btn"
						title={moveEarlier}
						aria-label={moveEarlier}
						onClick={() => onMove(id, -1)}
					>
						<ChevronLeft size={9} />
					</button>
				)}
				{!isLast && (
					<button
						type="button"
						className="widget-pill-btn"
						title={moveLater}
						aria-label={moveLater}
						onClick={() => onMove(id, 1)}
					>
						<ChevronRight size={9} />
					</button>
				)}
				<button
					type="button"
					className="widget-pill-btn widget-pill-btn--x"
					title={remove}
					aria-label={remove}
					onClick={() => onRemove(id)}
				>
					<X size={10} />
				</button>
			</div>
		</div>
	);
}

interface CommandButtonsConfigProps {
	value: CommandButtonId[];
	onChange: (value: CommandButtonId[]) => void;
}

export function CommandButtonsConfig({ value, onChange }: CommandButtonsConfigProps) {
	useTranslation();
	const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 5 } }));
	const available = COMMAND_BUTTONS.filter((id) => !value.includes(id));
	const full = value.length >= MAX_COMMAND_BUTTONS;

	const move = (id: CommandButtonId, by: -1 | 1) => {
		const from = value.indexOf(id);
		onChange(arrayMove(value, from, from + by));
	};

	const handleDragEnd = ({ active, over }: DragEndEvent) => {
		if (!over || active.id === over.id) return;
		const from = value.indexOf(active.id as CommandButtonId);
		const to = value.indexOf(over.id as CommandButtonId);
		if (from !== -1 && to !== -1) onChange(arrayMove(value, from, to));
	};

	return (
		<div className="widget-config command-buttons-config">
			<div className="widget-config-zone">
				<div className="widget-config-chips">
					<DndContext
						sensors={sensors}
						collisionDetection={closestCenter}
						onDragEnd={handleDragEnd}
					>
						<SortableContext items={value} strategy={rectSortingStrategy}>
							{value.map((id, i) => (
								<PlacedButton
									key={id}
									id={id}
									isFirst={i === 0}
									isLast={i === value.length - 1}
									onMove={move}
									onRemove={(removed) => onChange(value.filter((other) => other !== removed))}
								/>
							))}
						</SortableContext>
					</DndContext>
					{value.length === 0 && (
						<span className="widget-config-empty">{t("settings.commandButtons.empty")}</span>
					)}
				</div>
			</div>
			{available.length > 0 && (
				<div className="widget-config-pool">
					<div className="widget-config-pool-chips">
						{available.map((id) => {
							const { icon: Icon, labelKey } = BUTTON_DEFS[id];
							return (
								<button
									key={id}
									type="button"
									className="widget-pill widget-pill--available"
									disabled={full}
									title={
										full
											? t("settings.commandButtons.full", { max: MAX_COMMAND_BUTTONS })
											: undefined
									}
									onClick={() => onChange([...value, id])}
								>
									<Icon size={12} strokeWidth={2} />
									<span>{t(labelKey)}</span>
									<Plus size={10} />
								</button>
							);
						})}
					</div>
				</div>
			)}
		</div>
	);
}
