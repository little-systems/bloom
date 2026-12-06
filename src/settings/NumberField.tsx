import { useEffect, useState } from "react";

interface NumberFieldProps {
	value: number;
	min: number;
	max: number;
	step: number;
	unit: string;
	onCommit: (value: number) => void;
}

/**
 * A number box that lets you type freely and only commits a valid value on
 * blur or Enter, so a half-typed "2" never saves as the minimum.
 */
export function NumberField({ value, min, max, step, unit, onCommit }: NumberFieldProps) {
	const [draft, setDraft] = useState(String(value));
	useEffect(() => setDraft(String(value)), [value]);

	const commit = () => {
		const parsed = Number(draft);
		if (draft.trim() === "" || !Number.isFinite(parsed)) {
			setDraft(String(value));
			return;
		}
		onCommit(parsed);
		// The clamped value arrives through `value`; show it right away too.
		setDraft(String(Math.min(max, Math.max(min, Math.round(parsed)))));
	};

	return (
		<span className="number-field">
			<input
				type="number"
				className="settings-select"
				inputMode="numeric"
				min={min}
				max={max}
				step={step}
				value={draft}
				onChange={(e) => setDraft(e.target.value)}
				onBlur={commit}
				onKeyDown={(e) => {
					if (e.key === "Enter") e.currentTarget.blur();
				}}
			/>
			<span className="number-field-unit">{unit}</span>
		</span>
	);
}
