export type BloomWindowRole = "notch" | "dock" | "overlay" | "settings" | "other";

/** Window labels are `main`, `dock`, `overlay` plus `-2`, `-3`, ... for extra displays. */
export function windowRoleFromLabel(label: string): BloomWindowRole {
	if (label === "settings") return "settings";
	const roles: [string, BloomWindowRole][] = [
		["main", "notch"],
		["dock", "dock"],
		["overlay", "overlay"]
	];
	for (const [base, role] of roles) {
		if (label === base) return role;
		const prefix = `${base}-`;
		if (label.startsWith(prefix) && /^\d+$/.test(label.slice(prefix.length))) return role;
	}
	return "other";
}

export const isNotchWindowLabel = (label: string) => windowRoleFromLabel(label) === "notch";
export const isDockWindowLabel = (label: string) => windowRoleFromLabel(label) === "dock";
export const isOverlayWindowLabel = (label: string) => windowRoleFromLabel(label) === "overlay";
