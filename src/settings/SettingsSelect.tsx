import {
	useCallback,
	useEffect,
	useId,
	useLayoutEffect,
	useRef,
	useState,
	type CSSProperties,
	type KeyboardEvent
} from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown } from "lucide-react";

export interface SettingsSelectOption {
	value: string;
	label: string;
	disabled?: boolean;
}

interface SettingsSelectProps {
	value: string;
	options: readonly SettingsSelectOption[];
	onChange: (value: string) => void;
	ariaLabel?: string;
	className?: string;
}

interface MenuPosition {
	left: number;
	top?: number;
	bottom?: number;
	width: number;
	maxHeight: number;
	zoom: number;
	transformOrigin: string;
}

/**
 * Styled replacement for the browser `<select>`. Native select popups ignore
 * the settings theme on Windows, so this renders an accessible listbox in a
 * portal with its own positioning and keyboard navigation.
 */
export function SettingsSelect({
	value,
	options,
	onChange,
	ariaLabel,
	className
}: SettingsSelectProps) {
	const [open, setOpen] = useState(false);
	const [menuPosition, setMenuPosition] = useState<MenuPosition | null>(null);
	const triggerRef = useRef<HTMLButtonElement>(null);
	const menuRef = useRef<HTMLDivElement>(null);
	const optionRefs = useRef<Array<HTMLButtonElement | null>>([]);
	const listboxId = useId();
	const selected = options.find((option) => option.value === value);

	const updateMenuPosition = useCallback(() => {
		const trigger = triggerRef.current;
		if (!trigger) return;
		const rect = trigger.getBoundingClientRect();
		const margin = 8;
		const gap = 6;
		// The settings container applies the Bloom scale as CSS zoom, which
		// does not reach a body-level portal. Scale the menu to match it.
		const container = document.querySelector<HTMLElement>(".settings-container");
		const explicitZoom = container ? parseFloat(container.dataset.settingsScale || "") : NaN;
		const rawZoom = Number.isFinite(explicitZoom)
			? explicitZoom
			: container
				? parseFloat(getComputedStyle(container).zoom || "1")
				: 1;
		const zoom = Number.isFinite(rawZoom) && rawZoom > 0 ? rawZoom : 1;

		// Widen the menu to fit its widest option on a single line (never narrower than the
		// trigger). This avoids wrapped labels and the scrollbar they used to force on lists like
		// the language picker, while still clamping to the viewport.
		const maxMenuWidth = Math.max(120, window.innerWidth - margin * 2);
		let widestLabel = 0;
		menuRef.current?.querySelectorAll<HTMLElement>(".settings-select-option-label").forEach((el) => {
			widestLabel = Math.max(widestLabel, el.scrollWidth, el.offsetWidth);
		});
		// Option horizontal padding (10 + 10), gap (12), selected check (13), menu padding (4 + 4)
		// and border (1 + 1) in unscaled local pixels.
		const optionChrome = 20 + 12 + 13 + 8 + 2;
		const naturalWidth = widestLabel > 0 ? widestLabel + optionChrome : 0;
		const minWidth = Math.max(120, rect.width) / zoom;
		const localWidth = Math.min(
			maxMenuWidth / zoom,
			Math.max(minWidth, naturalWidth)
		);
		const width = localWidth * zoom;
		const left = Math.max(
			margin,
			Math.min(rect.left, Math.max(margin, window.innerWidth - width - margin))
		);
		const maxHeightCap = 320;
		const estimatedHeight = Math.min(maxHeightCap, options.length * 36 + 8);
		const spaceBelow = window.innerHeight - rect.bottom - gap - margin;
		const spaceAbove = rect.top - gap - margin;

		if (spaceBelow >= estimatedHeight || spaceBelow >= spaceAbove) {
			setMenuPosition({
				left,
				top: rect.bottom + gap,
				width: localWidth,
				maxHeight: Math.max(72, Math.min(maxHeightCap, spaceBelow)) / zoom,
				zoom,
				transformOrigin: "top left"
			});
		} else {
			setMenuPosition({
				left,
				bottom: window.innerHeight - rect.top + gap,
				width: localWidth,
				maxHeight: Math.max(72, Math.min(maxHeightCap, spaceAbove)) / zoom,
				zoom,
				transformOrigin: "bottom left"
			});
		}
	}, [options.length]);

	const close = useCallback((refocus = false) => {
		setOpen(false);
		if (refocus) triggerRef.current?.focus();
	}, []);

	const choose = useCallback(
		(next: string) => {
			close(true);
			if (next !== value) onChange(next);
		},
		[close, onChange, value]
	);

	useLayoutEffect(() => {
		if (!open) return;
		updateMenuPosition();
		const selectedIndex = options.findIndex((option) => option.value === value && !option.disabled);
		const firstEnabledIndex = options.findIndex((option) => !option.disabled);
		const target =
			optionRefs.current[selectedIndex >= 0 ? selectedIndex : firstEnabledIndex] ??
			optionRefs.current.find((option) => option && !option.disabled);
		target?.focus();
		// Only focus/position when the menu opens; option changes while open do not move it.
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [open]);

	useEffect(() => {
		if (!open) return;
		const onPointerDown = (event: PointerEvent) => {
			const target = event.target as Node | null;
			if (!target) return;
			if (triggerRef.current?.contains(target) || menuRef.current?.contains(target)) return;
			close();
		};
		const onScroll = (event: Event) => {
			const target = event.target;
			if (target instanceof Node && menuRef.current?.contains(target)) return;
			close();
		};
		const onBlur = () => close();
		document.addEventListener("pointerdown", onPointerDown, true);
		window.addEventListener("resize", updateMenuPosition);
		window.addEventListener("scroll", onScroll, true);
		window.addEventListener("blur", onBlur);
		return () => {
			document.removeEventListener("pointerdown", onPointerDown, true);
			window.removeEventListener("resize", updateMenuPosition);
			window.removeEventListener("scroll", onScroll, true);
			window.removeEventListener("blur", onBlur);
		};
	}, [close, open, updateMenuPosition]);

	const handleMenuKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
		const enabledOptions = optionRefs.current.filter(
			(option): option is HTMLButtonElement => !!option && !option.disabled
		);
		if (enabledOptions.length === 0) return;
		const currentIndex = enabledOptions.findIndex((option) => option === document.activeElement);
		if (event.key === "ArrowDown" || event.key === "ArrowUp") {
			event.preventDefault();
			const delta = event.key === "ArrowDown" ? 1 : -1;
			const nextIndex =
				currentIndex < 0
					? 0
					: (currentIndex + delta + enabledOptions.length) % enabledOptions.length;
			enabledOptions[nextIndex].focus();
		} else if (event.key === "Home") {
			event.preventDefault();
			enabledOptions[0].focus();
		} else if (event.key === "End") {
			event.preventDefault();
			enabledOptions[enabledOptions.length - 1].focus();
		} else if (event.key === "Escape") {
			event.preventDefault();
			close(true);
		} else if (event.key === "Tab") {
			close();
		}
	};

	const menuStyle: CSSProperties | undefined = menuPosition
		? {
				left: menuPosition.left,
				top: menuPosition.top,
				bottom: menuPosition.bottom,
				width: menuPosition.width,
				maxHeight: menuPosition.maxHeight,
				transform:
					menuPosition.zoom !== 1 ? `scale(${menuPosition.zoom})` : undefined,
				transformOrigin: menuPosition.transformOrigin
			}
		: undefined;

	return (
		<>
			<button
				ref={triggerRef}
				type="button"
				className={`settings-select${open ? " open" : ""}${className ? ` ${className}` : ""}`}
				aria-haspopup="listbox"
				aria-expanded={open}
				aria-controls={open ? listboxId : undefined}
				aria-label={ariaLabel}
				title={selected?.label ?? value}
				onClick={() => {
					if (open) close();
					else setOpen(true);
				}}
				onKeyDown={(event) => {
					if (event.key === "ArrowDown" || event.key === "ArrowUp") {
						event.preventDefault();
						setOpen(true);
					}
				}}
			>
				<span className="settings-select-value">{selected?.label ?? value}</span>
				<ChevronDown
					size={13}
					strokeWidth={2}
					className="settings-select-chevron"
					aria-hidden="true"
				/>
			</button>
			{open &&
				createPortal(
					<div
						ref={menuRef}
						id={listboxId}
						role="listbox"
						aria-label={ariaLabel}
						className="settings-select-menu"
						style={menuStyle}
						onKeyDown={handleMenuKeyDown}
					>
						{options.map((option, index) => {
							const isSelected = option.value === value;
							return (
								<button
									key={option.value}
									ref={(element) => {
										optionRefs.current[index] = element;
									}}
									type="button"
									role="option"
									aria-selected={isSelected}
									disabled={option.disabled}
									tabIndex={isSelected ? 0 : -1}
									className={`settings-select-option${isSelected ? " selected" : ""}`}
									onClick={() => {
										if (!option.disabled) choose(option.value);
									}}
								>
									<span className="settings-select-option-label">{option.label}</span>
									{isSelected && (
										<Check size={13} strokeWidth={2.4} aria-hidden="true" />
									)}
								</button>
							);
						})}
					</div>,
					document.body
				)}
		</>
	);
}
