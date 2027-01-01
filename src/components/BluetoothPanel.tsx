import { t, useTranslation } from "../i18n";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "../tauriEvent";
import {
	Bluetooth,
	Check,
	ChevronLeft,
	EllipsisVertical,
	Gamepad2,
	Headphones,
	Keyboard,
	Laptop,
	LoaderCircle,
	Mouse,
	Plus,
	Smartphone,
	Watch
} from "lucide-react";
import { deviceArtFor } from "../devices/deviceArtFor";
import { DEVICE_LOOKS, deviceLookFor, setDeviceLook } from "../devices/deviceLooks";
import "./QuickPanel.css";

interface BtDevice {
	id: string;
	name: string;
	kind: string;
	form: string | null;
	connected: boolean;
	battery: number | null;
	can_connect: boolean;
}

interface BtNearbyDevice {
	id: string;
	name: string;
	kind: string;
}

interface BtPairingRequest {
	id: string;
	kind: "confirm" | "display" | "provide";
	pin: string | null;
}

const ERROR_TEXT: Record<string, string> = {
	get "not-found"() {
		return t("ui.bluetoothPanel.refreshAndTryAgain");
	},
	get unsupported() {
		return t("ui.bluetoothPanel.bloomCanConnectHeadphonesAndSpeakersOnly");
	},
	get timeout() {
		return t("ui.bluetoothPanel.theDeviceDidnTAnswerInTime");
	},
	get cancelled() {
		return t("ui.bluetoothPanel.pairingWasCancelled");
	},
	get failed() {
		return t("ui.bluetoothPanel.couldnTPairWithThisDevice");
	},
	get "not-ready"() {
		return t("ui.bluetoothPanel.putTheDeviceInPairingModeFirst");
	}
};

const errorText = (e: unknown) => ERROR_TEXT[String(e)] ?? String(e);

function KindIcon({ kind }: { kind: string }) {
	switch (kind) {
		case "audio":
			return <Headphones />;
		case "phone":
			return <Smartphone />;
		case "computer":
			return <Laptop />;
		case "keyboard":
			return <Keyboard />;
		case "mouse":
			return <Mouse />;
		case "gamepad":
			return <Gamepad2 />;
		case "wearable":
			return <Watch />;
		default:
			return <Bluetooth />;
	}
}

interface BluetoothPanelProps {
	enabled: boolean;
	onToggle: () => void;
	onBack: () => void;
	/** Keeps the notch open while a pairing is in progress. */
	onPinChange: (pinned: boolean) => void;
}

export function BluetoothPanel({ enabled, onToggle, onBack, onPinChange }: BluetoothPanelProps) {
	useTranslation();
	const [devices, setDevices] = useState<BtDevice[] | null>(null);
	const [busy, setBusy] = useState<string | null>(null);
	const [error, setError] = useState<{ id: string; text: string } | null>(null);
	// "Add device" mode lists nearby devices instead of paired ones.
	const [adding, setAdding] = useState(false);
	const [nearby, setNearby] = useState<BtNearbyDevice[]>([]);
	const [pairing, setPairing] = useState<string | null>(null);
	const [prompt, setPrompt] = useState<BtPairingRequest | null>(null);
	const [pin, setPin] = useState("");
	// The per-device options menu (device look and remove).
	const [menuFor, setMenuFor] = useState<string | null>(null);
	const [menuPos, setMenuPos] = useState<{
		left: number;
		top: number;
		width: number;
		maxHeight: number;
	} | null>(null);
	const qpRef = useRef<HTMLDivElement>(null);
	const menuRef = useRef<HTMLDivElement>(null);
	const menuTriggerRef = useRef<HTMLButtonElement | null>(null);
	// Bumped when a device's look is picked, so its row shows the new pick.
	const [, setLooksVersion] = useState(0);

	const refresh = useCallback(async () => {
		try {
			setDevices(await invoke<BtDevice[]>("bluetooth_list_devices"));
		} catch (e) {
			console.error("[bluetooth] list failed:", e);
			setDevices([]);
		}
	}, []);

	useEffect(() => {
		if (enabled) void refresh();
	}, [enabled, refresh]);

	useEffect(() => {
		let debounce: number | null = null;
		const unlistenChanged = listen("bluetooth-changed", () => {
			if (debounce !== null) window.clearTimeout(debounce);
			debounce = window.setTimeout(() => {
				debounce = null;
				void refresh();
			}, 300);
		});
		const unlistenNearby = listen<BtNearbyDevice[]>("bluetooth-nearby", (e) =>
			setNearby(e.payload)
		);
		const unlistenPrompt = listen<BtPairingRequest>("bluetooth-pairing-request", (e) => {
			setPin("");
			setPrompt(e.payload);
		});
		return () => {
			if (debounce !== null) window.clearTimeout(debounce);
			unlistenChanged.then((f) => f());
			unlistenNearby.then((f) => f());
			unlistenPrompt.then((f) => f());
			onPinChange(false);
		};
	}, [refresh, onPinChange]);

	// Look for pairable devices only while the add view is showing.
	useEffect(() => {
		if (!adding || !enabled) return;
		setNearby([]);
		invoke("bluetooth_discovery", { active: true }).catch((e) =>
			console.error("[bluetooth] discovery failed:", e)
		);
		return () => {
			invoke("bluetooth_discovery", { active: false }).catch(() => {});
		};
	}, [adding, enabled]);

	const closeMenu = () => {
		setMenuFor(null);
		setMenuPos(null);
	};

	const toggleMenu = (deviceId: string, trigger: HTMLButtonElement) => {
		if (menuFor === deviceId) {
			closeMenu();
			return;
		}
		menuTriggerRef.current = trigger;
		setMenuPos(null);
		setMenuFor(deviceId);
	};

	const updateMenuPosition = useCallback(() => {
		const trigger = menuTriggerRef.current;
		const panel = qpRef.current;
		if (!trigger || !panel) return;
		const triggerRect = trigger.getBoundingClientRect();
		const panelRect = panel.getBoundingClientRect();
		const panelWidth = panel.offsetWidth;
		const panelHeight = panel.offsetHeight;
		// The notch scale is CSS zoom, so the trigger's client rect is zoomed
		// while the menu's offsets are not. Work in the panel's own pixels.
		const scale = panelWidth > 0 ? panelRect.width / panelWidth : 1;
		const triggerRight = (triggerRect.right - panelRect.left) / scale;
		const triggerTop = (triggerRect.top - panelRect.top) / scale;
		const triggerBottom = (triggerRect.bottom - panelRect.top) / scale;
		const gap = 6;
		const edge = 6;
		const width = Math.min(192, panelWidth - edge * 2);
		const left = Math.max(edge, Math.min(triggerRight - width, panelWidth - width - edge));
		const maxHeight = Math.max(80, panelHeight - edge * 2);
		const fittedHeight = Math.min(menuRef.current?.offsetHeight ?? 180, maxHeight);
		const below = triggerBottom + gap;
		const spaceBelow = panelHeight - edge - below;
		const spaceAbove = triggerTop - gap - edge;
		let top: number;
		if (spaceBelow >= fittedHeight) top = below;
		else if (spaceAbove >= fittedHeight) top = triggerTop - gap - fittedHeight;
		else if (spaceBelow >= spaceAbove) top = below;
		else top = triggerTop - gap - fittedHeight;
		setMenuPos({
			left,
			top: Math.max(edge, Math.min(top, panelHeight - edge - fittedHeight)),
			width,
			maxHeight
		});
	}, []);

	useLayoutEffect(() => {
		if (menuFor) updateMenuPosition();
	}, [menuFor, updateMenuPosition]);

	useEffect(() => {
		if (!menuFor) return;
		const onPointerDown = (event: PointerEvent) => {
			const target = event.target as Node | null;
			if (!target) return;
			if (menuTriggerRef.current?.contains(target) || menuRef.current?.contains(target)) return;
			setMenuFor(null);
			setMenuPos(null);
		};
		const onKeyDown = (event: KeyboardEvent) => {
			if (event.key !== "Escape") return;
			event.stopPropagation();
			setMenuFor(null);
			setMenuPos(null);
		};
		const onScroll = (event: Event) => {
			if (event.target instanceof Node && menuRef.current?.contains(event.target)) return;
			setMenuFor(null);
			setMenuPos(null);
		};
		const onBlur = () => {
			setMenuFor(null);
			setMenuPos(null);
		};
		document.addEventListener("pointerdown", onPointerDown, true);
		document.addEventListener("keydown", onKeyDown, true);
		window.addEventListener("resize", updateMenuPosition);
		window.addEventListener("scroll", onScroll, true);
		window.addEventListener("blur", onBlur);
		return () => {
			document.removeEventListener("pointerdown", onPointerDown, true);
			document.removeEventListener("keydown", onKeyDown, true);
			window.removeEventListener("resize", updateMenuPosition);
			window.removeEventListener("scroll", onScroll, true);
			window.removeEventListener("blur", onBlur);
		};
	}, [menuFor, updateMenuPosition]);

	useEffect(() => {
		if (menuFor && devices && !devices.some((device) => device.id === menuFor)) {
			setMenuFor(null);
			setMenuPos(null);
		}
	}, [devices, menuFor]);

	const setConnected = async (device: BtDevice, connected: boolean) => {
		setBusy(device.id);
		setError(null);
		try {
			await invoke("bluetooth_set_connected", { id: device.id, connected });
		} catch (e) {
			setError({ id: device.id, text: errorText(e) });
		} finally {
			setBusy(null);
			void refresh();
		}
	};

	const remove = async (device: BtDevice) => {
		setBusy(device.id);
		try {
			await invoke("bluetooth_unpair", { id: device.id });
		} catch (e) {
			setError({ id: device.id, text: errorText(e) });
		} finally {
			setBusy(null);
			void refresh();
		}
	};

	const pair = async (device: BtNearbyDevice) => {
		setPairing(device.id);
		setPrompt(null);
		setError(null);
		onPinChange(true);
		try {
			await invoke("bluetooth_pair", { id: device.id });
			setAdding(false);
			void refresh();
		} catch (e) {
			setError({ id: device.id, text: errorText(e) });
		} finally {
			setPairing(null);
			setPrompt(null);
			onPinChange(false);
		}
	};

	const answer = (accept: boolean) => {
		invoke("bluetooth_pairing_respond", { accept, pin: accept ? pin : null }).catch(() => {});
		setPrompt(null);
	};

	const statusText = (d: BtDevice) => {
		if (busy === d.id)
			return d.connected ? t("ui.bluetoothPanel.disconnecting") : t("ui.bluetoothPanel.connecting");
		if (!d.connected) return t("notch.commandCenter.notConnected");
		return d.battery !== null
			? t("ui.bluetoothPanel.connectedValue1", { value1: d.battery })
			: t("notch.commandCenter.connected");
	};

	const renderPrompt = () => {
		if (!prompt) return null;
		if (prompt.kind === "display") {
			return (
				<span className="qp-note">
					{t("ui.bluetoothPanel.type")}
					<strong className="qp-pin">{prompt.pin}</strong>{" "}
					{t("ui.bluetoothPanel.onTheDeviceThenPressEnterOnIt")}
				</span>
			);
		}
		if (prompt.kind === "confirm") {
			return (
				<>
					<span className="qp-note">
						{t("ui.bluetoothPanel.doesTheDeviceShow")}
						<strong className="qp-pin">{prompt.pin}</strong>?
					</span>
					<div className="qp-btn-row">
						<button className="qp-btn primary" onClick={() => answer(true)}>
							{t("ui.bluetoothPanel.yesPair")}
						</button>
						<button className="qp-btn" onClick={() => answer(false)}>
							{t("ui.bluetoothPanel.no")}
						</button>
					</div>
				</>
			);
		}
		return (
			<>
				<input
					className="qp-input"
					placeholder={t("ui.bluetoothPanel.pinShownOnTheDevice")}
					autoFocus
					value={pin}
					onChange={(e) => setPin(e.target.value)}
					onKeyDown={(e) => {
						e.stopPropagation();
						if (e.key === "Enter" && pin) answer(true);
						if (e.key === "Escape") answer(false);
					}}
				/>
				<div className="qp-btn-row">
					<button className="qp-btn primary" disabled={!pin} onClick={() => answer(true)}>
						{t("ui.bluetoothPanel.pair")}
					</button>
					<button className="qp-btn" onClick={() => answer(false)}>
						{t("common.cancel")}
					</button>
				</div>
			</>
		);
	};

	const renderNearby = () => {
		if (nearby.length === 0) {
			return (
				<div className="qp-empty">
					<LoaderCircle className="qp-spin" />
					<span>{t("ui.bluetoothPanel.lookingForDevicesMakeSureYoursIsInPairingMode")}</span>
				</div>
			);
		}
		return (
			<ul className="qp-list">
				{nearby.map((d) => {
					const isPairing = pairing === d.id;
					return (
						<li key={d.id} className={`qp-row ${isPairing ? "expanded" : ""}`}>
							<button
								className="qp-row-main"
								disabled={pairing !== null}
								onClick={() => void pair(d)}
							>
								<span className="qp-row-icon">
									<KindIcon kind={d.kind} />
								</span>
								<span className="qp-row-text">
									<span className="qp-row-name">{d.name}</span>
									<span className="qp-row-sub">
										{isPairing
											? t("ui.bluetoothPanel.pairing")
											: t("ui.bluetoothPanel.clickToPair")}
									</span>
								</span>
								{isPairing && <LoaderCircle className="qp-row-badge qp-spin" />}
							</button>
							{isPairing && prompt?.id === d.id && (
								<div className="qp-row-actions">{renderPrompt()}</div>
							)}
							{error?.id === d.id && <div className="qp-error">{error.text}</div>}
						</li>
					);
				})}
			</ul>
		);
	};

	// Per-device options: what the connection popup draws for an audio device,
	// and removing the pairing. The look guess comes from the name and class;
	// a neckband or a device named with a model code can't be told apart from
	// headphones, so it can be picked here.
	const renderDeviceMenu = () => {
		if (!menuFor || !devices) return null;
		const d = devices.find((device) => device.id === menuFor);
		if (!d) return null;
		const picked = deviceLookFor(d.name);
		const shown = picked ?? deviceArtFor(d);
		const hasSections = d.kind === "audio" || !d.can_connect;
		return (
			<div
				ref={menuRef}
				className={`qp-menu${menuPos ? " open" : ""}`}
				role="menu"
				aria-label={d.name}
				style={{
					left: menuPos?.left ?? 0,
					top: menuPos?.top ?? 0,
					width: menuPos?.width ?? 192,
					maxHeight: menuPos?.maxHeight,
					visibility: menuPos ? "visible" : "hidden"
				}}
				onClick={(e) => e.stopPropagation()}
			>
				{d.kind === "audio" && (
					<div
						className="qp-menu-section"
						role="group"
						aria-label={t("ui.bluetoothPanel.looksLike")}
					>
						<span className="qp-menu-label">{t("ui.bluetoothPanel.looksLike")}</span>
						{DEVICE_LOOKS.map((look) => {
							const selectedLook = shown === look.art;
							return (
								<button
									key={look.art}
									type="button"
									className={`qp-menu-item ${selectedLook ? "selected" : ""}`}
									role="menuitemradio"
									aria-checked={selectedLook}
									onClick={() => {
										// Picking what Bloom would guess anyway clears the pick,
										// so a later, better guess still applies.
										setDeviceLook(d.name, look.art === deviceArtFor(d) ? null : look.art);
										setLooksVersion((v) => v + 1);
										closeMenu();
									}}
								>
									<span>{look.label}</span>
									{selectedLook && <Check size={13} strokeWidth={2.4} aria-hidden="true" />}
								</button>
							);
						})}
					</div>
				)}
				{!d.can_connect && (
					<div className="qp-menu-section">
						<span className="qp-menu-note">
							{t("ui.bluetoothPanel.connectsOnItsOwnWhenItSTurnedOnAnd")}
						</span>
					</div>
				)}
				{hasSections && <div className="qp-menu-sep" role="separator" />}
				<button
					type="button"
					className="qp-menu-item danger"
					role="menuitem"
					onClick={() => {
						closeMenu();
						void remove(d);
					}}
				>
					<span>{t("common.remove")}</span>
				</button>
			</div>
		);
	};

	const renderDevices = () => {
		if (devices === null) {
			return (
				<div className="qp-empty">
					<LoaderCircle className="qp-spin" />
				</div>
			);
		}
		if (devices.length === 0) {
			return (
				<div className="qp-empty">
					<span>{t("ui.bluetoothPanel.noPairedDevices")}</span>
					<button className="qp-btn" onClick={() => setAdding(true)}>
						{t("ui.bluetoothPanel.addDevice")}
					</button>
				</div>
			);
		}
		return (
			<ul className="qp-list">
				{devices.map((d) => {
					const isBusy = busy === d.id;
					const rowContent = (
						<>
							<span className="qp-row-icon">
								<KindIcon kind={d.kind} />
							</span>
							<span className="qp-row-text">
								<span className="qp-row-name">{d.name}</span>
								<span className="qp-row-sub">{statusText(d)}</span>
							</span>
							{isBusy && <LoaderCircle className="qp-row-spinner qp-spin" aria-hidden="true" />}
						</>
					);
					return (
						<li key={d.id} className={`qp-row ${d.connected ? "active" : ""}`}>
							<div className="qp-row-line">
								{d.can_connect ? (
									<button
										className="qp-row-main"
										disabled={isBusy}
										onClick={() => void setConnected(d, !d.connected)}
										title={
											d.connected
												? t("ui.bluetoothPanel.disconnect")
												: t("ui.bluetoothPanel.connect")
										}
									>
										{rowContent}
									</button>
								) : (
									<div
										className="qp-row-main qp-row-static"
										title={t("ui.bluetoothPanel.connectsOnItsOwnWhenItSTurnedOnAnd")}
									>
										{rowContent}
									</div>
								)}
								<button
									type="button"
									className="qp-row-menu-btn"
									aria-label={t("ui.bluetoothPanel.deviceOptionsFor", { name: d.name })}
									aria-haspopup="menu"
									aria-expanded={menuFor === d.id}
									disabled={isBusy}
									onClick={(e) => toggleMenu(d.id, e.currentTarget)}
								>
									<EllipsisVertical aria-hidden="true" />
								</button>
							</div>
							{error?.id === d.id && <div className="qp-error">{error.text}</div>}
						</li>
					);
				})}
			</ul>
		);
	};

	return (
		<div ref={qpRef} className="qp" onClick={(e) => e.stopPropagation()}>
			<div className="qp-header">
				<button
					className="qp-icon-btn"
					onClick={adding ? () => setAdding(false) : onBack}
					aria-label={
						adding ? t("ui.bluetoothPanel.backToDevices") : t("ui.bluetoothPanel.backToControls")
					}
				>
					<ChevronLeft />
				</button>
				<span className="qp-title">
					{adding ? t("ui.bluetoothPanel.addADevice") : t("notch.commandCenter.bluetooth")}
				</span>
				{!adding && (
					<button
						className="qp-icon-btn"
						onClick={() => setAdding(true)}
						disabled={!enabled}
						aria-label={t("ui.bluetoothPanel.addADevice")}
						title={t("ui.bluetoothPanel.addADevice")}
					>
						<Plus />
					</button>
				)}
				<button
					className={`qp-switch ${enabled ? "on" : ""}`}
					role="switch"
					aria-checked={enabled}
					aria-label={t("notch.commandCenter.bluetooth")}
					onClick={onToggle}
				>
					<span />
				</button>
			</div>
			<div className="qp-body">
				{!enabled ? (
					<div className="qp-empty">{t("ui.bluetoothPanel.bluetoothIsOff")}</div>
				) : adding ? (
					renderNearby()
				) : (
					renderDevices()
				)}
			</div>
			<button className="qp-footer" onClick={() => invoke("open_bluetooth_settings")}>
				{t("ui.bluetoothPanel.moreBluetoothSettings")}
			</button>
			{renderDeviceMenu()}
		</div>
	);
}
